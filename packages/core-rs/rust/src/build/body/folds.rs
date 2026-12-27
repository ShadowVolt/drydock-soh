// SPDX-License-Identifier: MIT
//! Where an area with a straight rim folds when its points leave its plane: along straight lines between its own points, as a face of a plain part does (hull/fold.rs).
//! It gets no point in its middle and none on its sides, so nothing changes beside it.

use crate::build::cdt::{circle_middle, orient, triangulate};
use crate::build::hull::fold::{fitted_plane, FACE_FLAT_FT};
use crate::build::hull::kernel::{inside2, plane_axes, SNAP_FT};
use crate::build::hull::regions::segment_dist;
use crate::js::jsmath::hypot2;
use crate::vec3::{distance, dot, length, newell, sub, Vec2, Vec3};
use std::collections::HashMap;

/// Twice this many square feet or less have no side that they face to.
const NO_WIDTH: f64 = 1e-9;
/// Two lengths that differ by no more than this share of them are alike, as those on the two sides of a ship are.
const ALIKE: f64 = 1e-6;

/// The rings that an area comes apart into, by the numbers of its points: each is flat or has four corners, which may bend. `was`: where its points were before the edit, if it
/// had the same ones; `now`: where they are. `taken`: whether a line runs between two of them already, beside other areas.
///
/// It folds between the points that stay at the two ends of each run of moved ones, and of three moved ones or more between the first and the last too. What is bent still
/// comes apart into triangles, and those side by side that lie in one plane are one again. A body that is kept alike folds alike on both sides. None where it can't be done with its own points alone.
pub(super) fn folds(was: Option<&[Vec3]>, now: &[Vec3], taken: &dyn Fn(usize, usize) -> bool) -> Option<Vec<Vec<usize>>> {
    // In the plane it lay in no two of its lines cross, wherever its points are now.
    let lay = was.filter(|w| lies_flat(w));
    let folded = |places: &[Vec3], moved: &dyn Fn(usize) -> bool| -> Option<Vec<Vec<usize>>> {
        let outline = in_plane(places);
        let mut pieces = vec![(0..now.len()).collect::<Vec<usize>>()];
        for [a, b] in chords(&outline, moved).into_iter().filter(|[a, b]| !taken(*a, *b)) {
            part(&mut pieces, a, b);
        }
        let mut out = vec![];
        for r in pieces {
            if r.len() <= 4 || lies_flat(&at(&r, now)) { out.push(r) } else { out.extend(triangles(&r, &outline)?) }
        }
        joined(even(out, &outline, now)?, now, taken).filter(|l| l.len() > 1)
    };
    let still = |_: usize| false;
    lay.and_then(|w| folded(w, &|k| w[k] != now[k])).or_else(|| folded(now, &still)).or_else(|| folded(was?, &still))
}

fn at(ring: &[usize], places: &[Vec3]) -> Vec<Vec3> {
    ring.iter().map(|k| places[*k]).collect()
}

fn lies_flat(places: &[Vec3]) -> bool {
    fitted_plane(places).is_some_and(|p| p.off <= FACE_FLAT_FT)
}

/// The outline as it is seen from the side it faces, counterclockwise.
fn in_plane(places: &[Vec3]) -> Vec<Vec2> {
    let n = newell(places);
    let l = length(&n).max(f64::MIN_POSITIVE);
    let axes = plane_axes(&n.map(|x| x / l));
    // From one of its points, so far from the origin the places keep their digits.
    places.iter().map(|p| axes.map(|a| dot(&sub(p, &places[0]), &a))).collect()
}

/// The lines it folds along, those of them that lie inside it. None cross, as no two runs of moved points have a point in common.
fn chords(outline: &[Vec2], moved: &dyn Fn(usize) -> bool) -> Vec<[usize; 2]> {
    let n = outline.len();
    let Some(still) = (0..n).find(|k| !moved(*k)) else { return vec![] };
    let on = |k: usize| (still + k) % n;
    let clear = |[a, b]: &[usize; 2]| {
        let (p, q) = (&outline[*a], &outline[*b]);
        let crosses = |k: usize| {
            let (c, d) = (k, (k + 1) % n);
            let (r, s) = (&outline[c], &outline[d]);
            ![c, d].iter().any(|x| x == a || x == b) && orient(p, q, r) * orient(p, q, s) < 0.0 && orient(r, s, p) * orient(r, s, q) < 0.0
        };
        let beside = a == b || (a + 1) % n == *b || (b + 1) % n == *a;
        !beside && inside2(&[(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0], outline) && !(0..n).any(|k| (k != *a && k != *b && segment_dist(&outline[k], p, q) <= SNAP_FT) || crosses(k))
    };
    let mut out: Vec<[usize; 2]> = vec![];
    let mut k = 1;
    while k < n {
        let first = k;
        while k < n && moved(on(k)) {
            k += 1;
        }
        if k == first {
            k += 1;
            continue;
        }
        for l in [[on(first - 1), on(k)], [on(first), on(k - 1)]].into_iter().filter(clear) {
            if !out.iter().any(|x| *x == l || *x == [l[1], l[0]]) {
                out.push(l);
            }
        }
    }
    out
}

/// Parts the ring that has both points along the line between them.
fn part(rings: &mut Vec<Vec<usize>>, a: usize, b: usize) {
    let place = |r: &Vec<usize>| Some((r.iter().position(|p| *p == a)?, r.iter().position(|p| *p == b)?));
    let Some((r, (i, j))) = rings.iter().enumerate().find_map(|(r, l)| Some((r, place(l)?))) else { return };
    let (i, j) = (i.min(j), i.max(j));
    let ring = &rings[r];
    let (one, other) = (ring[i..=j].to_vec(), ring[j..].iter().chain(&ring[..=i]).copied().collect::<Vec<_>>());
    if one.len() > 2 && other.len() > 2 {
        rings[r] = one;
        rings.push(other);
    }
}

/// A ring cut in triangles between its own points.
fn triangles(ring: &[usize], outline: &[Vec2]) -> Option<Vec<Vec<usize>>> {
    let own: Vec<Vec2> = ring.iter().map(|k| outline[*k]).collect();
    let n = own.len() as u32;
    let sides: Vec<[u32; 2]> = (0..n).map(|i| [i, (i + 1) % n]).collect();
    let mut tris = triangulate(&own, &sides, "this face").ok()?.tris;
    tris.retain(|t| inside2(&[0, 1].map(|k| t.iter().map(|i| own[*i as usize][k]).sum::<f64>() / 3.0), &own));
    (tris.len() + 2 == own.len()).then(|| tris.iter().map(|t| t.iter().map(|i| ring[*i as usize]).collect()).collect())
}

/// The lines between two pieces, by their ends with the lower first, each with the piece that goes along it so and the one that comes back. None where the pieces don't make up
/// the area: they lie over each other, as where its outline touches itself.
fn between(pieces: &[Vec<usize>], n: usize) -> Option<Vec<(usize, usize, usize, usize)>> {
    let mut of: HashMap<(usize, usize), usize> = HashMap::new();
    for (i, r) in pieces.iter().enumerate() {
        for l in sides(r) {
            if of.insert(l, i).is_some() {
                return None;
            }
        }
    }
    let whole = (0..n).all(|k| of.contains_key(&(k, (k + 1) % n)));
    let all = pieces.iter().enumerate().flat_map(|(i, r)| sides(r).map(move |l| (l, i)));
    whole.then(|| all.filter(|((a, b), _)| a < b).filter_map(|((a, b), i)| Some((a, b, i, *of.get(&(b, a))?))).collect())
}

fn sides(r: &[usize]) -> impl Iterator<Item = (usize, usize)> + '_ {
    (0..r.len()).map(|k| (r[k], r[(k + 1) % r.len()]))
}

/// Where four points lie on one circle nothing says which way their two triangles part: it is by the shorter line as they are now, and where both are as long the two stay one
/// piece. So the halves of a body that is kept alike fold alike, and so does a face across its middle.
fn even(mut pieces: Vec<Vec<usize>>, outline: &[Vec2], now: &[Vec3]) -> Option<Vec<Vec<usize>>> {
    /// Each time gives a shorter line, so it comes to rest by itself; this many are enough for any outline somebody drew.
    const ROUNDS: usize = 16;
    // The four corners round a line between two triangles, and how much longer it is than the other way across. None where it is said already which way they part.
    let across = |pieces: &[Vec<usize>], (a, b, i, j): (usize, usize, usize, usize)| {
        let tip = |r: &Vec<usize>| r.iter().copied().find(|p| *p != a && *p != b).filter(|_| r.len() == 3 && r.contains(&a) && r.contains(&b));
        let (c, d) = (tip(&pieces[i])?, tip(&pieces[j])?);
        let m = circle_middle(&outline[a], &outline[b], &outline[c])?;
        let far = |k: usize| hypot2(outline[k][0] - m[0], outline[k][1] - m[1]);
        let more = distance(&now[a], &now[b]) / distance(&now[c], &now[d]) - 1.0;
        ((far(d) - far(a)).abs() <= ALIKE * far(a)).then_some((c, d, more))
    };
    for _ in 0..ROUNDS {
        let mut rests = true;
        for l in between(&pieces, outline.len())? {
            if let Some((c, d, _)) = across(&pieces, l).filter(|x| x.2 > ALIKE) {
                (pieces[l.2], pieces[l.3], rests) = (vec![l.0, d, c], vec![d, l.1, c], false);
            }
        }
        if rests {
            break;
        }
    }
    for l in between(&pieces, outline.len())? {
        if let Some((c, d, _)) = across(&pieces, l).filter(|x| x.2.abs() <= ALIKE) {
            (pieces[l.2], pieces[l.3]) = (vec![l.0, d, l.1, c], vec![]);
        }
    }
    pieces.retain(|r| !r.is_empty());
    Some(pieces)
}

/// The pieces with those side by side that lie in one plane made one. None where one of the lines left between them is taken.
fn joined(mut pieces: Vec<Vec<usize>>, now: &[Vec3], taken: &dyn Fn(usize, usize) -> bool) -> Option<Vec<Vec<usize>>> {
    // What a piece became part of.
    let mut into: Vec<usize> = (0..pieces.len()).collect();
    for (a, b, i, j) in between(&pieces, now.len())? {
        let [i, j] = [i, j].map(|mut k| {
            while into[k] != k {
                k = into[k];
            }
            k
        });
        if let Some(r) = one_of(&pieces[i], &pieces[j], (a, b), now).filter(|_| i != j) {
            (pieces[i], pieces[j], into[j]) = (r, vec![], i);
        } else if taken(a, b) {
            return None;
        }
    }
    pieces.retain(|r| !r.is_empty());
    Some(pieces)
}

/// Two rings on either side of the line from `a` to `b`, which the first goes along, as one. None where they don't lie in one plane or one of them is turned over in it.
fn one_of(p: &[usize], q: &[usize], (a, b): (usize, usize), now: &[Vec3]) -> Option<Vec<usize>> {
    let from = |r: &[usize], x: usize| -> Option<Vec<usize>> {
        let k = r.iter().position(|y| *y == x)?;
        Some(r[k..].iter().chain(&r[..k]).copied().collect())
    };
    let (mut ring, rest) = (from(p, b)?, from(q, a)?);
    ring.extend(&rest[1..rest.len() - 1]);
    let [n, m] = [p, q].map(|r| newell(&at(r, now)));
    let one_way = length(&n) <= NO_WIDTH || length(&m) <= NO_WIDTH || dot(&n, &m) > 0.0;
    (one_way && lies_flat(&at(&ring, now))).then_some(ring)
}
