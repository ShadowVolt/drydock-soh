// SPDX-License-Identifier: MIT
//! The sides of a room that gets another outline. Everything the record keeps for one side names it by its number, as "p1.2": a barrier or
//! an edge left open, paint, a wall changed by hand, a joint. An outline with a corner more counts its sides anew, so here each side is
//! known by where it lies, once for all of them.
//!
//! - An outline that was dragged keeps its numbers, and one that only begins at another corner is turned to begin where the old one did:
//!   then every name still holds.
//! - Else a side takes over from the old ones in whose place it lies, looking the same way. People may fall at an edge, so a side is left
//!   open only where all of it was.

use super::contents::{read_side, SideOf};
use super::edges::{chosen_edges, with_chosen_edges};
use super::extent::walked_space;
use super::moves::listed;
use super::platforms::platform_of;
use super::shape::{floor_at, straight_outline, ROUND_WALL_FT};
use super::work::Work;
use crate::build::room_owned::{owned_states, OwnedState};
use crate::companion::{LinkEnd, LinkOn, OwnedJob, OwnedPart, Piece, RoomLink, RoomRecord, Space, Text, Walked};
use crate::format::errors::SohError;
use crate::js::jsmath::hypot2;
use crate::vec3::{area_twice, Vec2};
use std::collections::{HashMap, HashSet};

/// How far off an old side a new one may lie and be in its place; on a curve, as far as its flats stand off it besides.
const IN_PLACE_FT: f64 = 0.05;
/// A side is asked this often along it.
const EVERY_FT: f64 = 0.25;
/// Floors this near each other are one, for pieces of other names.
const ONE_FLOOR_FT: f64 = 1.0;

/// A side of a piece: its flats, each with its way out of the room.
struct Line<'a> {
    piece: &'a Piece,
    side: usize,
    flats: Vec<(Vec2, Vec2, Vec2)>,
    curved: bool,
}

impl Line<'_> {
    fn key(&self) -> String {
        format!("{}.{}", self.piece.id, self.side)
    }

    fn out(&self) -> Vec2 {
        let sum = self.flats.iter().fold([0.0; 2], |a, f| {
            let l = hypot2(f.1[0] - f.0[0], f.1[1] - f.0[1]);
            [a[0] + f.2[0] * l, a[1] + f.2[1] * l]
        });
        let l = hypot2(sum[0], sum[1]);
        if l > 0.0 { [sum[0] / l, sum[1] / l] } else { [0.0; 2] }
    }

    /// Whether all of it lies on these.
    fn is_on(&self, others: &[&Line]) -> bool {
        !others.is_empty()
            && self.flats.iter().all(|(a, b, out)| {
                let n = (hypot2(b[0] - a[0], b[1] - a[1]) / EVERY_FT).ceil().max(1.0);
                (0..n as usize).map(|i| (i as f64 + 0.5) / n).all(|t| {
                    let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                    others.iter().any(|o| self.is_at(&p, out, o))
                })
            })
    }

    fn is_at(&self, p: &Vec2, out: &Vec2, o: &Line) -> bool {
        let most = if self.curved || o.curved { IN_PLACE_FT + ROUND_WALL_FT } else { IN_PLACE_FT };
        let level = self.piece.id == o.piece.id || (floor_at(&self.piece.floor, p) - floor_at(&o.piece.floor, p)).abs() < ONE_FLOOR_FT;
        level && o.flats.iter().any(|(a, b, n)| {
            let d = [b[0] - a[0], b[1] - a[1]];
            let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-12)).clamp(0.0, 1.0);
            along(out, n) > 0.9 && hypot2(p[0] - a[0] - d[0] * t, p[1] - a[1] - d[1] * t) <= most
        })
    }
}

fn along(a: &Vec2, b: &Vec2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn far(a: &Vec2, b: &Vec2) -> f64 {
    hypot2(a[0] - b[0], a[1] - b[1])
}

fn lines(pieces: &[Piece]) -> Vec<Line<'_>> {
    pieces.iter().flat_map(lines_of).collect()
}

fn lines_of(piece: &Piece) -> Vec<Line<'_>> {
    let (l, sides) = straight_outline(&piece.outline, ROUND_WALL_FT / 4.0);
    lines_by(piece, &l, &sides)
}

/// The sides of an outline cut straight, by the number each flat has.
fn lines_by<'a>(piece: &'a Piece, l: &[Vec2], sides: &[u32]) -> Vec<Line<'a>> {
    let turn = area_twice(l).signum();
    let n = sides.iter().max().map_or(0, |m| *m as usize + 1);
    let mut out: Vec<Line> = (0..n).map(|side| Line { piece, side, flats: vec![], curved: sides.iter().filter(|s| **s as usize == side).count() > 1 }).collect();
    for (i, side) in sides.iter().enumerate() {
        let (a, b) = (l[i], l[(i + 1) % l.len()]);
        let long = far(&a, &b);
        if long > 1e-9 {
            out[*side as usize].flats.push((a, b, [(b[1] - a[1]) / long * turn, (a[0] - b[0]) / long * turn]));
        }
    }
    out
}

/// How a piece's sides are numbered after an edit.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Numbers {
    /// As they were.
    Kept,
    /// As they were once the new outline begins at this corner of it. `exact`: every corner is where it was.
    From { corner: usize, exact: bool },
    Other,
}

fn numbers(was: &Piece, now: &Piece) -> Numbers {
    let (a, b) = (lines_of(was), lines_of(now));
    let n = a.len();
    if n != b.len() || n == 0 {
        return Numbers::Other;
    }
    let corners = |s: usize| (0..n).map(move |i| far(&was.outline[i].at, &now.outline[(i + s) % n].at));
    // A side that is where another number was: that other side is still there, so these aren't the same.
    let same_place = |x: &Line, y: &Line| {
        let ends = |l: &Line| [l.piece.outline[l.side].at, l.piece.outline[(l.side + 1) % n].at];
        let ([p, q], [r, s]) = (ends(x), ends(y));
        along(&x.out(), &y.out()) > 0.9 && (far(&p, &r).max(far(&q, &s)) < IN_PLACE_FT || far(&p, &s).max(far(&q, &r)) < IN_PLACE_FT)
    };
    let clash = |s: usize| a.iter().enumerate().any(|(i, x)| b.iter().enumerate().any(|(j, y)| j != (i + s) % n && same_place(x, y)));
    let fits = |s: usize| (0..n).all(|i| along(&a[i].out(), &b[(i + s) % n].out()) > 0.5);
    // One corner or one side dragged, however far, or an outline whose sides all look as they did.
    let still = corners(0).filter(|d| *d < IN_PLACE_FT).count();
    if (still + 2 >= n || fits(0)) && !clash(0) {
        return Numbers::Kept;
    }
    let sum = |s: usize| corners(s).sum::<f64>();
    let best = (1..n).filter(|s| fits(*s) && !clash(*s)).min_by(|x, y| sum(*x).total_cmp(&sum(*y)));
    best.map_or(Numbers::Other, |corner| Numbers::From { corner, exact: corners(corner).all(|d| d < IN_PLACE_FT) })
}

/// The sides a drawn space had and has.
#[derive(Clone)]
pub(super) struct Sides {
    was: Vec<Piece>,
    /// For an old piece whose curves were cut straight: the old side each corner's side is of.
    of: HashMap<Text, Vec<u32>>,
    now: Vec<Piece>,
    /// The old pieces whose numbers still say the same sides: for what is on a wall, and for the edges, which also have to be where they were
    /// unless they were dragged there.
    walls: HashSet<Text>,
    edges: HashSet<Text>,
    /// Both are drawn, in one frame, so places can be compared.
    drawn: bool,
}

impl Sides {
    /// Of a space `was` (none when it wasn't drawn in this frame), and the one that takes its place, whose outlines are turned to begin where
    /// the old ones did.
    pub(super) fn new(was: Option<Vec<Piece>>, now: &mut Space) -> Sides {
        let (Some(was), Space::Pieces(now)) = (was, now) else { return Sides::none() };
        let (mut walls, mut edges) = (HashSet::new(), HashSet::new());
        // A piece was parted, and a wall of it is a new piece's now: it goes by place, or its paint would stay on the cut.
        let new: Vec<Piece> = now.iter().filter(|q| !was.iter().any(|p| p.id == q.id)).cloned().collect();
        let handed_on = |p: &Piece, q: &Piece| {
            let (own, others) = (lines_of(q), lines(&new));
            !new.is_empty() && lines_of(p).iter().any(|l| !l.is_on(&own.iter().collect::<Vec<_>>()) && l.is_on(&others.iter().collect::<Vec<_>>()))
        };
        for p in &was {
            let Some(q) = now.iter_mut().find(|q| q.id == p.id) else { continue };
            let how = if handed_on(p, q) { Numbers::Other } else { numbers(p, q) };
            if let Numbers::From { corner, .. } = how {
                q.outline.rotate_left(corner);
            }
            if how != Numbers::Other {
                walls.insert(p.id.clone());
            }
            if matches!(how, Numbers::Kept | Numbers::From { exact: true, .. }) {
                edges.insert(p.id.clone());
            }
        }
        Sides { was, of: HashMap::new(), now: now.clone(), walls, edges, drawn: true }
    }

    fn none() -> Sides {
        Sides { was: vec![], of: HashMap::new(), now: vec![], walls: HashSet::new(), edges: HashSet::new(), drawn: false }
    }

    /// Of a space some of whose pieces were cut: only one that is just as it was keeps its numbers.
    pub(super) fn cut(was: Option<Vec<Piece>>, now: Option<Vec<Piece>>) -> Sides {
        let (Some(was), Some(now)) = (was, now) else { return Sides::none() };
        let kept: HashSet<Text> = was.iter().filter(|p| now.contains(p)).map(|p| p.id.clone()).collect();
        Sides { was, of: HashMap::new(), now, walls: kept.clone(), edges: kept, drawn: true }
    }

    /// Of where people walk, for a record `now` that has its new spaces, `seen` being of its walls. `was`: the pieces it had for the one and for
    /// the other, as `new` takes them.
    pub(super) fn of_walked([was_seen, was]: [&Option<Vec<Piece>>; 2], seen: &Sides, now: &mut RoomRecord) -> Sides {
        match &mut now.walked {
            Walked::Space(s) => Sides::new(was.clone(), s),
            Walked::Nowhere => Sides::none(),
            Walked::Seen if was == was_seen => seen.clone(),
            // The outlines are the walls', turned already.
            Walked::Seen => Sides::new(was.clone(), &mut now.seen.clone()),
        }
    }

    /// Of a space scaled from `was` to `now`, whose curves are cut straight by it: `cut` gives the old side each new one of a piece is of.
    pub(super) fn scaled(was: Option<Vec<Piece>>, now: &Space, cut: &dyn Fn(&Piece) -> Vec<u32>) -> Sides {
        let (Some(was), Space::Pieces(now)) = (was, now) else { return Sides::none() };
        let of: HashMap<Text, Vec<u32>> = was.iter().map(|p| (p.id.clone(), cut(p))).filter(|(_, l)| l.iter().enumerate().any(|(i, s)| i != *s as usize)).collect();
        let kept: HashSet<Text> = was.iter().map(|p| p.id.clone()).filter(|k| !of.contains_key(k)).collect();
        Sides { was: now.clone(), of, now: now.clone(), walls: kept.clone(), edges: kept, drawn: true }
    }

    fn old_lines(&self) -> Vec<Line<'_>> {
        let mut out = vec![];
        for p in &self.was {
            out.extend(match self.of.get(&p.id) {
                Some(sides) => lines_by(p, &p.outline.iter().map(|c| c.at).collect::<Vec<_>>(), sides),
                None => lines_of(p),
            });
        }
        out
    }

    /// Whether some walls are numbered anew, so that what is on them goes by place.
    pub(super) fn anew(&self) -> bool {
        self.drawn && self.was.iter().any(|p| !self.walls.contains(&p.id))
    }

    /// The surfaces that take over from others though they lie elsewhere now, as old and new keys: those of a piece that kept its numbers, floors
    /// and ceilings of one name, and a side beside one that is where it was, looking the same way.
    pub(super) fn moved(&self) -> Vec<(String, String)> {
        let mut out = vec![];
        let (was, now) = (self.old_lines(), lines(&self.now));
        for p in self.was.iter().filter(|p| self.now.iter().any(|q| q.id == p.id)) {
            out.extend(["floor", "ceiling"].map(|k| (format!("{k} {}", p.id), format!("{k} {}", p.id))));
            if self.walls.contains(&p.id) {
                out.extend((0..p.outline.len()).map(|i| (format!("wall {}.{i}", p.id), format!("wall {}.{i}", p.id))));
                continue;
            }
            let (a, b): (Vec<&Line>, Vec<&Line>) = (was.iter().filter(|l| l.piece.id == p.id).collect(), now.iter().filter(|l| l.piece.id == p.id).collect());
            let (n, m) = (a.len(), b.len());
            let there = |i: usize, j: usize| a[i].is_on(&[b[j]]) || b[j].is_on(&[a[i]]);
            let mut taken: HashSet<usize> = HashSet::new();
            for i in (0..n).filter(|i| !(0..m).any(|j| there(*i, j))) {
                let next_to = |j: usize| there((i + n - 1) % n, (j + m - 1) % m) || there((i + 1) % n, (j + 1) % m);
                let to = (0..m).find(|j| !taken.contains(j) && !(0..n).any(|k| there(k, *j)) && along(&a[i].out(), &b[*j].out()) > 0.98 && next_to(*j));
                if let Some(j) = to {
                    taken.insert(j);
                    out.push((format!("wall {}", a[i].key()), format!("wall {}", b[j].key())));
                }
            }
        }
        out
    }

    /// Whether a key names a side of a drawn piece whose number says nothing any more; its key alone where there is a word before it.
    fn lost(&self, key: &Text) -> bool {
        matches!(read_side(key), Some(SideOf::Wall { piece, .. }) if !self.edges.contains(&piece) && piece.as_str().is_some_and(is_piece))
    }

    /// Of some old sides, by their keys, the new ones that they are or that lie on them.
    pub(super) fn keep(&self, keys: &[Text]) -> Vec<Text> {
        let (gone, mut out): (Vec<&Text>, Vec<Text>) = (keys.iter().filter(|k| self.lost(k)).collect(), keys.iter().filter(|k| !self.lost(k) && read_side(k).is_some()).cloned().collect());
        for k in self.over(&gone).0.into_iter().map(Text::from) {
            if !out.contains(&k) {
                out.push(k);
            }
        }
        out
    }

    /// The new sides all of which lies on these old ones, by their keys, and the old ones of which some isn't among those.
    fn over(&self, old: &[&Text]) -> (Vec<String>, Vec<String>) {
        let names: Vec<String> = old.iter().map(|k| { let k = k.to_string(); k.strip_prefix("wall ").unwrap_or(&k).to_owned() }).collect();
        let (was, now) = (self.old_lines(), lines(&self.now));
        let mine: Vec<&Line> = was.iter().filter(|l| names.contains(&l.key())).collect();
        let on: Vec<&Line> = now.iter().filter(|l| !self.edges.contains(&l.piece.id) && l.is_on(&mine)).collect();
        let less = names.iter().filter(|k| !mine.iter().any(|l| l.key() == **k && l.is_on(&on))).cloned().collect();
        (on.iter().map(|l| l.key()).collect(), less)
    }
}

/// A leg of a corridor is named "l2".
fn is_piece(id: &str) -> bool {
    id.strip_prefix('p').is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
}

/// The pieces of a space that is drawn as such.
pub(super) fn drawn(s: Option<&Space>) -> Option<Vec<Piece>> {
    if let Some(Space::Pieces(l)) = s { Some(l.clone()) } else { None }
}

/// Has the record of a room, which has its new spaces already, name its sides anew: the edges left open or held, the barriers the user changed or took
/// away, and the walls its joints say they are in. Says which edges are guarded again. `seen` is of its walls, `walked` of where people walk.
/// Before `make::remake`.
pub(super) fn rename_sides(w: &mut Work, key: &Text, seen: &Sides, walked: &Sides) -> Result<(), SohError> {
    let r = w.room(key)?;
    let had = chosen_edges(&r);
    let (gone, mut open): (Vec<Text>, Vec<Text>) = had.iter().cloned().partition(|k| walked.lost(k));
    let (on, mut less) = walked.over(&gone.iter().collect::<Vec<_>>());
    for k in on.iter().map(|k| Text::from(k.as_str())) {
        if !open.contains(&k) {
            open.push(k);
        }
    }
    if open != had {
        w.set_room(key, with_chosen_edges(&r, open));
    }
    let platform = platform_of(&r).is_some();
    let mut shut = if platform { vec![] } else { std::mem::take(&mut less) };
    // A sight barrier stands along the seen walls, or round where people walk in a model.
    let of_sight = if seen.drawn { seen } else { walked };
    shut.extend(rename_barriers(w, key, OwnedJob::Edge, "", walked)?);
    rename_barriers(w, key, OwnedJob::Sight, "wall ", of_sight)?;
    for (k, l) in w.rooms().links.iter() {
        let end = |x: &LinkEnd| match x {
            // Told by its place from now on.
            LinkEnd::Room { room, at, on: Some(o) } if seen.drawn && room == key && o.edge.is_some() && o.piece.as_ref().is_some_and(|p| !seen.edges.contains(p)) => LinkEnd::Room { room: room.clone(), at: *at, on: Some(LinkOn { edge: None, ..o.clone() }) },
            x => x.clone(),
        };
        let ends: Vec<LinkEnd> = l.ends.iter().map(end).collect();
        if ends != l.ends {
            w.set_link(k, RoomLink { ends, ..(**l).clone() });
        }
    }
    // Of a platform these were the held ones, and what is left out is open.
    if !less.is_empty() {
        let [edge, was, are, them] = if less.len() == 1 { ["edge", "was", "is", "it"] } else { ["edges", "were", "are", "them"] };
        w.note(format!("{} has another outline now. Its {edge} {} {was} held and {are} open now. Hold {them} again if you want that.", r.name, listed(&less)));
    }
    // A barrier somebody took away from a platform leaves its edge open, as it is by itself.
    if !shut.is_empty() && !platform {
        shut.sort();
        shut.dedup();
        let edge = if shut.len() == 1 { "edge" } else { "edges" };
        w.note(format!("{} has another outline now. Its {edge} {} had no barrier, and Drydock guards the edges there again. Leave them open again if that was on purpose.", r.name, listed(&shut)));
    }
    Ok(())
}

/// The barriers of one kind that a room has along its sides, under the names those have now. Gives the sides without one whose place isn't
/// without one any more.
fn rename_barriers(w: &mut Work, key: &Text, job: OwnedJob, word: &str, sides: &Sides) -> Result<Vec<String>, SohError> {
    let r = w.room(key)?;
    if !r.parts.iter().any(|p| p.job == job && sides.lost(&p.key)) {
        return Ok(vec![]);
    }
    let states = owned_states(w.design(), w.companion(), &key.to_string())?;
    let (old, mut parts): (Vec<OwnedPart>, Vec<OwnedPart>) = r.parts.iter().cloned().partition(|p| p.job == job && sides.lost(&p.key));
    let mut used: HashSet<Text> = parts.iter().filter(|p| p.job == job).map(|p| p.key.clone()).collect();
    let mut taken_away: Vec<&Text> = vec![];
    for p in &old {
        let Some(id) = p.part else {
            taken_away.push(&p.key);
            continue;
        };
        let to = sides.over(&[&p.key]).0.into_iter().map(|k| Text::from(format!("{word}{k}"))).find(|k| !used.contains(k));
        let follows = states.iter().any(|s| s.job == job && p.key == *s.key.as_str() && s.state == OwnedState::Follows);
        let next = match to {
            Some(k) => OwnedPart { key: k, ..p.clone() },
            // A name no side has: Drydock's goes when the room is made again, and the user's stays as it stands.
            None if follows => OwnedPart { key: format!("was {}", p.key).into(), ..p.clone() },
            None => OwnedPart { key: format!("yours {id}").into(), users: true, ..p.clone() },
        };
        used.insert(next.key.clone());
        parts.push(next);
    }
    let (on, shut) = sides.over(&taken_away);
    if let Some(first) = old.iter().find(|p| p.part.is_none()) {
        for k in on.iter().map(|k| Text::from(format!("{word}{k}"))) {
            if used.insert(k.clone()) {
                parts.push(OwnedPart { key: k, ..first.clone() });
            }
        }
    }
    parts.sort_by_key(|p| p.job as u8);
    w.set_owned(key, parts);
    Ok(shut)
}

/// The drawn pieces of a room's walls, and of where its people walk.
pub(super) fn drawn_of(r: &RoomRecord) -> [Option<Vec<Piece>>; 2] {
    [drawn(Some(&r.seen)), drawn(walked_space(r))]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::{Ceiling, Corner, Slope};

    fn piece(at: &[[f64; 2]]) -> Piece {
        let flat = |z: f64| Slope { z, x: 0.0, y: 0.0 };
        Piece { id: "p1".into(), outline: at.iter().map(|at| Corner { at: *at, bulge: None }).collect(), floor: flat(0.0), ceiling: Ceiling::Slope(flat(9.0)) }
    }

    #[test]
    fn a_side_is_known_by_where_it_lies() {
        let was = piece(&[[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]]);
        let how = |at: &[[f64; 2]]| numbers(&was, &piece(at));
        // A side dragged, a corner dragged, the whole made larger.
        assert_eq!(how(&[[0.0, 0.0], [40.0, 0.0], [40.0, 8.0], [0.0, 8.0]]), Numbers::Kept);
        assert_eq!(how(&[[0.0, 0.0], [10.0, 0.0], [2.0, 30.0], [0.0, 8.0]]), Numbers::Kept);
        assert_eq!(how(&[[-3.0, -3.0], [14.0, -3.0], [14.0, 12.0], [-3.0, 12.0]]), Numbers::Kept);
        assert_eq!(how(&[[10.0, 8.0], [0.0, 8.0], [0.0, 0.0], [10.0, 0.0]]), Numbers::From { corner: 2, exact: true });
        // An alcove in the first side: the others are three and four numbers on, and the first is in two.
        let mut now = Space::Pieces(vec![piece(&[[0.0, 0.0], [4.0, 0.0], [4.0, -3.0], [6.0, -3.0], [6.0, 0.0], [10.0, 0.0], [10.0, 9.0], [0.0, 9.0]])]);
        let s = Sides::new(Some(vec![was]), &mut now);
        let over = |k: &str| s.over(&[&Text::from(k)]);
        assert_eq!(over("p1.0"), (vec!["p1.0".to_owned(), "p1.4".to_owned()], vec!["p1.0".to_owned()]));
        // The side over there is a foot longer than it was: not all of it was open.
        assert_eq!(over("p1.1"), (vec![], vec!["p1.1".to_owned()]));
        assert!(s.anew() && s.moved().contains(&("wall p1.2".to_owned(), "wall p1.6".to_owned())));
    }
}
