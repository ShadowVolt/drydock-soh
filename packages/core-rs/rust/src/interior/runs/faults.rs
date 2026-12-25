// SPDX-License-Identifier: MIT
//! What is wrong with a corridor's path: a bend too tight for its width, a corner whose inner sides cross before a leg ends, and legs that
//! lie across each other. Told from the shape as it would be made, cut by cut, so nothing is refused that would come out sound: a step
//! aside nearer than the corridor is wide passes when its corners are square ones. Legs that only touch, wall to wall, pass too.
//!
//! None of it is asked by `Path::new`: a ship that has such a corridor from before opens, answers every question about it, and can have
//! its path changed bit by bit, as long as nothing gets worse. A check names it (checks_shape.rs, `corridor-folds`).

use super::*;
use crate::js::jsnum::js_round;
use crate::vec3::box_of;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FaultKind {
    /// A bend of a smaller radius than the section reaches in.
    Tight,
    /// The inner sides at a corner cross before one of its legs ends.
    Fold,
    /// Two legs lie across each other, or a bent one across itself.
    Cross,
}

/// One fault of a run, in words that say what would do.
#[derive(Clone, Debug)]
pub struct RunFault {
    pub kind: FaultKind,
    /// The legs it is about, by their ids.
    pub legs: [Text; 2],
    /// How bad it is, in feet.
    pub by: f64,
    /// Without a full stop at the end.
    pub words: String,
    /// Where, in the run's frame.
    pub at: Vec3,
}

/// Sides this much the wrong way round are a rounding.
const FOLD_FT: f64 = 0.01;
/// Legs that reach this little into each other only touch.
const TOUCH_FT: f64 = 0.05;
/// A turn past this goes straight back, as far as anyone can lay a corridor.
const BACK_DEG: f64 = 175.0;

/// Everything wrong with a run: bends first, then corners, then legs that cross.
pub fn run_faults(run: &Run) -> Result<Vec<RunFault>, SohError> {
    let p = Path::new(run)?;
    let cuts = p.cuts(ROUND_WALL_FT);
    let rings: Vec<Corners> = cuts.iter().map(|c| corners(&p, c)).collect();
    let mut out = p.tight();
    let tight: Vec<Text> = out.iter().map(|f| f.legs[0].clone()).collect();
    out.extend(p.folds(&cuts, &rings).into_iter().filter(|f| !f.legs.iter().any(|l| tight.contains(l))));
    out.extend(p.crossings(&cuts, &rings));
    Ok(out)
}

/// The first fault that `was` didn't have, or has less of; any fault without it.
pub(super) fn first_new(run: &Run, was: Option<&Run>) -> Result<Option<RunFault>, SohError> {
    let all = run_faults(run)?;
    if all.is_empty() {
        return Ok(None);
    }
    let old = was.map(run_faults).transpose()?.unwrap_or_default();
    Ok(all.into_iter().find(|f| !old.iter().any(|o| o.kind == f.kind && o.legs == f.legs && f.by <= o.by + 1e-6)))
}

/// Refuses a path with a fault, for whoever draws or changes one; `was` is the path it takes the place of, whose own faults may stay.
pub fn check_run(run: &Run, was: Option<&Run>) -> Result<(), SohError> {
    super::section::check_shape(run)?;
    first_new(run, was)?.map_or(Ok(()), |f| Err(bad(&f.words)))
}

/// Rounded up to a hundredth, so that the figure told is one that works.
fn up(x: f64) -> f64 {
    (x * 100.0 - 1e-6).ceil() / 100.0
}

impl Path<'_> {
    fn ids(&self, a: usize, b: usize) -> [Text; 2] {
        [self.run.legs[a].id.clone(), self.run.legs[b].id.clone()]
    }

    fn tight(&self) -> Vec<RunFault> {
        let mut out = vec![];
        for (i, l) in self.lines.iter().enumerate() {
            let least = self.least_radius(i);
            if l.radius < least - 1e-6 {
                let words = format!("Leg {} bends too tightly for a hallway this wide. Its bend has a radius of {}, and the least that works is {}", i + 1, long(l.radius), long(up(least)));
                out.push(RunFault { kind: FaultKind::Tight, legs: self.ids(i, i), by: least - l.radius, words, at: l.point(0.5) });
            }
        }
        out
    }

    /// Corners whose inner sides cross before the leg's other end: there one of the leg's four edges runs backward.
    fn folds(&self, cuts: &[Cut], rings: &[Corners]) -> Vec<RunFault> {
        let mut out: Vec<RunFault> = vec![];
        for i in 1..cuts.len() {
            let (a, b) = (&cuts[i - 1], &cuts[i]);
            if a.blunt == Some(Blunt::Before) {
                continue;
            }
            let v = sub(&b.at, &a.at);
            let way = if self.stand == Stand::Upright { unit_level(&v) } else { unit_recip_or_zero(&v) };
            let edge = |k: usize| dot(&sub(&rings[i][k], &rings[i - 1][k]), &way);
            let k = (1..4).fold(0, |m, k| if edge(k) < edge(m) { k } else { m });
            let short = -edge(k);
            if short <= FOLD_FT {
                continue;
            }
            // What each end takes of the leg on that side; the sharper corner is the one to name.
            let takes = [dot(&sub(&rings[i - 1][k], &a.at), &way), dot(&sub(&b.at, &rings[i][k]), &way)];
            let corner = [!same_way(&a.into, &a.on), !same_way(&b.into, &b.on)];
            let at_end = match corner {
                [true, true] => takes[1] > takes[0],
                [first, last] if first || last => last,
                // Between two cuts of one bend: that is the bend's own fault.
                _ => continue,
            };
            let c = if at_end { b } else { a };
            let (leg, n) = (b.leg, self.lines.len());
            let legs = if at_end { [leg, (leg + 1) % n] } else { [(leg + n - 1) % n, leg] };
            let fault = RunFault { kind: FaultKind::Fold, legs: self.ids(legs[0], legs[1]), by: short, words: self.fold_words(legs, leg, c, short, takes[usize::from(at_end)], length(&v) / dot(&v, &way).max(1e-9)), at: c.at };
            match out.iter_mut().find(|f| f.legs == fault.legs) {
                Some(f) if f.by < fault.by => *f = fault,
                Some(_) => {}
                None => out.push(fault),
            }
        }
        out
    }

    /// `slope`: how much longer the leg is than its way in plan.
    fn fold_words(&self, legs: [usize; 2], leg: usize, c: &Cut, short: f64, takes: f64, slope: f64) -> String {
        let deg = |x: f64| x * 180.0 / PI;
        let (l, turn) = (&self.lines[leg], deg(acos(clamp(dot(&c.into, &c.on), -1.0, 1.0))));
        let corner = format!("The corner between legs {} and {} of the hallway", legs[0] + 1, legs[1] + 1);
        // The turn whose inner side would just fit, where the section stands level and square.
        let level = self.stand == Stand::Upright && l.facing.is_none() && l.bend == 0.0 && self.lines.iter().all(|l| l.roll == 0.0);
        let most = if level { deg(2.0 * atan((takes - short) / (self.run.width / 2.0))).floor() } else { 0.0 };
        let less = if most >= 5.0 { format!(", or turn by {most}° at most") } else { ", or turn less sharply".to_owned() };
        if turn > BACK_DEG {
            return format!("{corner} turns right back, so the two lie on each other. Lead it aside before it goes back{less}");
        }
        let turn = js_round(turn);
        if l.bend != 0.0 {
            return format!("{corner} turns by {turn}°, and the inner side of leg {}, which is curved, is too short for that. Make the curve wider, or have the two legs meet more smoothly", leg + 1);
        }
        format!("{corner} turns by {turn}°, and leg {} is too short for that: its inner side would run backward. Make the leg {} long or more{less}", leg + 1, long(up(l.len + short * slope)))
    }

    /// Legs that lie across each other. Stretches next to each other share their cut, so only the others can.
    fn crossings(&self, cuts: &[Cut], rings: &[Corners]) -> Vec<RunFault> {
        let blocks: Vec<Block> = (1..rings.len()).filter_map(|i| Block::new(cuts[i].leg, &rings[i - 1], &rings[i])).collect();
        let n = blocks.len();
        let mut out: Vec<RunFault> = vec![];
        for i in 0..n {
            for j in i + 2..n {
                if self.run.closed && i == 0 && j + 1 == n {
                    continue;
                }
                let (a, b) = (&blocks[i], &blocks[j]);
                let deep = a.reaches_into(b);
                if deep <= TOUCH_FT {
                    continue;
                }
                let (x, y) = (a.leg.min(b.leg), a.leg.max(b.leg));
                let legs = self.ids(x, y);
                match out.iter_mut().find(|f| f.legs == legs) {
                    Some(f) => f.by = f.by.max(deep),
                    None => {
                        let last = self.lines.len() - 1;
                        let words = if x == y {
                            format!("Leg {} of the hallway runs into itself. Bend it less, or make its curve wider", x + 1)
                        } else if x == 0 && y == last && !self.run.closed && length(&sub(&self.lines[0].a, &self.lines[last].b)) < self.run.width {
                            format!("Legs 1 and {} of the hallway run into each other. Have it end where it starts, as a loop, or end it farther away", y + 1)
                        } else {
                            format!("Legs {} and {} of the hallway run through each other. Lead one of them round, or make two hallways with a room where they meet", x + 1, y + 1)
                        };
                        out.push(RunFault { kind: FaultKind::Cross, legs, by: deep, words, at: lerp(&a.middle(), &b.middle(), 0.5) });
                    }
                }
            }
        }
        out
    }
}

/// The stretch of a corridor between two cuts, as the eight corners it is spanned by.
struct Block {
    leg: usize,
    at: [Vec3; 8],
    lo: Vec3,
    hi: Vec3,
    /// The ways its sides face, and those its edges run.
    faces: Vec<Vec3>,
    edges: Vec<Vec3>,
}

impl Block {
    fn new(leg: usize, r: &Corners, s: &Corners) -> Option<Block> {
        let at = [r[0], r[1], r[2], r[3], s[0], s[1], s[2], s[3]];
        let b = box_of(&at)?;
        let (mut faces, mut edges): (Vec<Vec3>, Vec<Vec3>) = (vec![], vec![]);
        let put = |to: &mut Vec<Vec3>, v: Vec3| {
            let l = length(&v);
            if l > 1e-6 {
                let v = scale(&v, 1.0 / l);
                if !to.iter().any(|w| dot(w, &v).abs() > 1.0 - 1e-12) {
                    to.push(v);
                }
            }
        };
        put(&mut faces, newell(r));
        put(&mut faces, newell(s));
        for k in 0..4 {
            let m = (k + 1) % 4;
            // A twisted side is two triangles.
            put(&mut faces, newell(&[r[k], r[m], s[m]]));
            put(&mut faces, newell(&[r[k], s[m], s[k]]));
            put(&mut edges, sub(&r[m], &r[k]));
            put(&mut edges, sub(&s[m], &s[k]));
            put(&mut edges, sub(&s[k], &r[k]));
        }
        Some(Block { leg, at, lo: b.min, hi: b.max, faces, edges })
    }

    fn middle(&self) -> Vec3 {
        scale(&self.at.iter().fold([0.0; 3], |s, p| add(&s, p)), 0.125)
    }

    /// How far the two lie in each other, by the way they are parted soonest; 0 or less when something lies between them (the separating
    /// axis theorem). A stretch with a twist counts as the hull of its corners.
    fn reaches_into(&self, o: &Block) -> f64 {
        let mut least = (0..3).map(|k| self.hi[k].min(o.hi[k]) - self.lo[k].max(o.lo[k])).fold(f64::INFINITY, f64::min);
        if least <= TOUCH_FT {
            return least;
        }
        let span = |at: &[Vec3; 8], n: &Vec3| at.iter().map(|p| dot(p, n)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
        let mut parted = |n: &Vec3| {
            let ((a, b), (c, d)) = (span(&self.at, n), span(&o.at, n));
            least = least.min(b.min(d) - a.max(c));
            least <= TOUCH_FT
        };
        if self.faces.iter().chain(&o.faces).any(&mut parted) {
            return least;
        }
        let across = self.edges.iter().flat_map(|a| o.edges.iter().map(move |b| cross(a, b))).filter(|n| length(n) > 1e-6);
        for n in across {
            if parted(&scale(&n, 1.0 / length(&n))) {
                break;
            }
        }
        least
    }
}
