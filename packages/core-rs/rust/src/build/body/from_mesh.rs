// SPDX-License-Identifier: MIT
//! A net for a part that has none, from its faces: a face the user sees is an area, a line is soft where the part is lit smooth across it, and all lines are straight. The
//! surface stays where it is: within 1e-9 ft, but for flat faces with more than four corners, which are cut anew and are flat to `FACE_FLAT_FT` alone.
//!
//! - **What a face is** says build/hull/faces.rs, the same as in edit mode, with its outline. Points on a straight side of it stay points of the body.
//! - **A face that bends** is one area if it has four corners, its two triangles parted as they are (`BodyArea::turned`). With more corners it comes apart into its
//!   triangles, as an area like that would be parted round a middle point and move. Flat is what is flat to `FACE_FLAT_FT`.
//! - **A face with a hole in it,** as round a pocket, or one that meets itself, is parted along edges between its triangles, into as few areas with one outline each
//!   as come out of growing them (`discs`).
//! - **A corner on a neighbor's edge** that isn't joined to it becomes a point of both.
//! - **What no net can say** is refused with its place: an edge with three faces, faces back to front.
//! - **New lines of such a body are straight,** as all of its lines are until somebody curves them.

use super::net::{pair, Net};
use super::shapes::net_from;
use super::skin::short_way;
use crate::build::hull::faces::{faces_of, two_at, Face, FaceKind};
use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::HullMesh;
use crate::build::hull::on_edges::on_edges;
use crate::build::hull::welded_view::{welded_view, WeldedView};
use crate::companion::body::{BodyDrawing, MOST_AREAS};
use crate::format::errors::SohError;
use crate::geometry::relight::cos_same;
use crate::interior::kept::MeshKept;
use crate::mesh::Mesh;
use crate::vec3::{dot, unit_recip_or_zero as unit};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// A net made from faces, not looked through yet (`Net::of` says what is left that can't be), and which of its areas each stored face became: one, several where a face came apart, none for a face without an area.
pub struct Found {
    pub net: BodyDrawing,
    pub of: Vec<Vec<u32>>,
}

/// By the part's faces: the page asks after each click, and an older part has thousands of them.
static FOUND: MeshKept<Arc<Found>> = MeshKept::new(200);

/// The net of a part's faces, in the ship's own frame. Refused in words, naming the first place, where an edge has three faces or two that lie back to
/// front.
pub fn net_of(faces: &Arc<Mesh>) -> Result<BodyDrawing, SohError> {
    let b = found(faces)?.net.clone();
    Net::of(&b)?;
    Ok(b)
}

/// The same with the areas of the stored faces, kept with the faces.
pub fn found(faces: &Arc<Mesh>) -> Result<Arc<Found>, SohError> {
    FOUND.get_or(faces, 0, || made(faces).map(Arc::new))
}

fn no<T>(why: String) -> Result<T, SohError> {
    Err(SohError::new(why))
}

/// An area to be.
struct Ring<'a> {
    /// Counterclockwise from outside, by the welded mesh's points.
    points: Vec<u32>,
    stored: Cow<'a, [u32]>,
    /// The line its two triangles share, where it isn't level.
    cut: Option<[u32; 2]>,
}

fn made(faces: &Arc<Mesh>) -> Result<Found, SohError> {
    let v = welded_view(faces);
    let m = &v.m;
    edges_fit(v)?;
    let tri = |i: &u32| m.tris[*i as usize].v;
    let mut rings: Vec<Ring> = vec![];
    for f in &faces_of(v).all {
        if !f.tris.iter().any(|i| three_points(m, *i)) {
            continue;
        }
        let live = || f.tris.iter().copied().filter(|i| three_points(m, *i));
        let alone = |i: &u32| Cow::Owned(vec![m.tris[*i as usize].face]);
        let Some(points) = one_outline(f).filter(|p| f.kind == FaceKind::Flat || p.len() == 3 || f.four_cornered()) else {
            if f.kind == FaceKind::Flat {
                rings.extend(discs(m, live().collect()).into_iter().map(|(points, stored)| Ring { points, stored: Cow::Owned(stored), cut: None }));
            } else {
                rings.extend(live().map(|i| Ring { points: outward(m, i).to_vec(), stored: alone(&i), cut: None }));
            }
            continue;
        };
        // Four corners that are level only so far go the way they were cut, too.
        let cut = if f.four_cornered() && f.plane.off > 1e-9 {
            let [a, b] = [tri(&f.tris[0]), tri(&f.tris[1])];
            a.into_iter().filter(|p| b.contains(p)).collect::<Vec<u32>>().try_into().ok()
        } else {
            None
        };
        rings.push(Ring { points, stored: Cow::Borrowed(&f.stored), cut });
    }
    if rings.is_empty() {
        return no("it has no faces".to_owned());
    }
    let rings = joined(v, rings);
    if rings.len() > MOST_AREAS {
        return no(format!("it has {} faces, and a body has at most {MOST_AREAS}. Merge its flat faces first", rings.len()));
    }
    // The points that a ring has, in the mesh's order.
    let mut number = vec![u32::MAX; m.pos.len()];
    rings.iter().flat_map(|r| &r.points).for_each(|p| number[*p as usize] = 0);
    let mut places = vec![];
    for (p, n) in number.iter_mut().enumerate().filter(|(_, n)| **n == 0) {
        *n = places.len() as u32;
        places.push(m.pos[p]);
    }
    let runs_on = light_across(v, &number);
    let numbered: Vec<Vec<u32>> = rings.iter().map(|r| r.points.iter().map(|p| number[*p as usize]).collect()).collect();
    let mut net = net_from(&places, &numbered, true, |p, q| runs_on.get(&pair(p, q)) != Some(&true));
    net.plain_lines = true;
    // Its areas are in the order of the rings.
    let mut of = vec![vec![]; faces.faces() as usize];
    for ((a, r), ring) in net.areas.iter_mut().zip(&rings).zip(&numbered) {
        r.stored.iter().for_each(|f| of[*f as usize].push(a.id));
        if let (Some(cut), [p, _, q, _]) = (r.cut, &r.points[..]) {
            let at = std::array::from_fn(|k| places[ring[k] as usize]);
            a.turned = short_way(&at, &std::array::from_fn(|k| a.ring[k])) != (cut.contains(p) && cut.contains(q));
        }
    }
    Ok(Found { net, of })
}

/// The rings with the corners in them that lie on one of their edges without being joined to it (build/hull/on_edges.rs): a hull that is closed is a closed body, whose
/// points take all that meets there along. One that isn't level comes apart into its two triangles for it.
fn joined<'a>(v: &WeldedView, rings: Vec<Ring<'a>>) -> Vec<Ring<'a>> {
    let mut on: HashMap<[u32; 2], Vec<(f64, u32)>> = HashMap::new();
    for x in on_edges(v) {
        on.entry(x.edge).or_default().push((x.share, x.corner));
    }
    if on.is_empty() {
        return rings;
    }
    on.values_mut().for_each(|l| l.sort_by(|a, b| a.0.total_cmp(&b.0)));
    let sides = |r: &[u32]| (0..r.len()).map(|k| [r[k], r[(k + 1) % r.len()]]).collect::<Vec<_>>();
    // Which way the rings run: the neighbor has to go along the edge the other way.
    let ways: HashSet<[u32; 2]> = rings.iter().flat_map(|r| sides(&r.points)).collect();
    let between = |r: &[u32], [a, b]: [u32; 2]| -> Vec<u32> {
        let Some(l) = on.get(&pair(a, b)) else { return vec![] };
        let mut l: Vec<u32> = l.iter().map(|x| x.1).filter(|p| !r.contains(p)).collect();
        if a > b {
            l.reverse();
        }
        let all: Vec<u32> = std::iter::once(a).chain(l.iter().copied()).chain([b]).collect();
        if all.windows(2).any(|w| ways.contains(&[w[0], w[1]])) { vec![] } else { l }
    };
    let with = |r: &[u32]| -> Vec<u32> { sides(r).into_iter().flat_map(|e| std::iter::once(e[0]).chain(between(r, e))).collect() };
    let mut out = vec![];
    for r in rings {
        let points = with(&r.points);
        if points.len() == r.points.len() {
            out.push(r);
            continue;
        }
        let ([a, b, c, d], Some(cut)) = (std::array::from_fn(|k| r.points[k % r.points.len()]), r.cut) else {
            out.push(Ring { points, ..r });
            continue;
        };
        let halves = if cut.contains(&a) { [[a, b, c], [a, c, d]] } else { [[a, b, d], [b, c, d]] };
        out.extend(halves.map(|h| Ring { points: with(&h), stored: r.stored.clone(), cut: None }));
    }
    out
}

/// Whether a triangle has three points. One without counts for nothing.
fn three_points(m: &HullMesh, i: u32) -> bool {
    let [a, b, c] = m.tris[i as usize].v;
    a != b && b != c && c != a
}

/// Refuses the first edge that no line can be: with three faces, or with two that lie back to front.
fn edges_fit(v: &WeldedView) -> Result<(), SohError> {
    let m = &v.m;
    for (e, users) in v.uses.iter() {
        let live = users.iter().filter(|i| three_points(m, **i)).count();
        if live < 2 || (live == 2 && two_at(m, *e, users).is_some()) {
            continue;
        }
        let [a, b] = [e.0, e.1].map(|p| point_text(&m.pos[p as usize]));
        return no(if live > 2 {
            format!("{live} of its faces meet at the edge from {a} to {b}, and an edge of a body has two. Take away the faces inside, or separate what only touches there")
        } else {
            format!("its two faces at the edge from {a} to {b} lie back to front. Turn one of them over first")
        });
    }
    Ok(())
}

/// A face's outline, counterclockwise from outside. None for one with a hole, that meets itself, or without an outline.
fn one_outline(f: &Face) -> Option<Vec<u32>> {
    match &f.loops[..] {
        [one] if one.len() > 2 => Some(one.iter().rev().copied().collect()),
        _ => None,
    }
}

/// A triangle's points counterclockwise from outside: the game's go round clockwise.
fn outward(m: &HullMesh, i: u32) -> [u32; 3] {
    let [a, b, c] = m.tris[i as usize].v;
    [a, c, b]
}

/// These triangles in pieces, each with one outline that goes through no point twice, and the stored faces of each. A piece grows by what lies on its rim as long as that
/// holds, so a face with one hole is a piece that goes nearly round it and a small one that closes the gap.
fn discs(m: &HullMesh, mut left: Vec<u32>) -> Vec<(Vec<u32>, Vec<u32>)> {
    let mut out = vec![];
    while !left.is_empty() {
        let first = left.remove(0);
        let mut ring = outward(m, first).to_vec();
        let mut stored = vec![m.tris[first as usize].face];
        loop {
            let before = left.len();
            left.retain(|i| {
                let taken = grown(&mut ring, outward(m, *i));
                if taken {
                    stored.push(m.tris[*i as usize].face);
                }
                !taken
            });
            if left.len() == before {
                break;
            }
        }
        stored.sort_unstable();
        stored.dedup();
        out.push((ring, stored));
    }
    out
}

/// Takes a triangle into a ring if it is one ring still.
fn grown(ring: &mut Vec<u32>, t: [u32; 3]) -> bool {
    let n = ring.len();
    // Where the ring goes along each side of it, the other way.
    let on: [Option<usize>; 3] = std::array::from_fn(|k| ring.iter().position(|p| *p == t[(k + 1) % 3]).filter(|i| ring[(i + 1) % n] == t[k]));
    match on.iter().flatten().count() {
        1 => {
            let Some((k, i)) = on.iter().enumerate().find_map(|(k, i)| i.map(|i| (k, i))) else { return false };
            let far = t[(k + 2) % 3];
            if ring.contains(&far) {
                return false;
            }
            ring.insert(i + 1, far);
            true
        }
        2 if n > 3 => {
            // The point between the two sides is inside now.
            let Some(free) = on.iter().position(Option::is_none) else { return false };
            ring.retain(|p| *p != t[(free + 2) % 3]);
            true
        }
        _ => false,
    }
}

/// For the edges between two faces whether the part is lit smooth across them: at both ends the corners on both sides have one normal. By the points' numbers, the lower first;
/// `u32::MAX` is a point that nobody asks about.
pub(super) fn light_across(v: &WeldedView, number: &[u32]) -> HashMap<[u32; 2], bool> {
    let (tris, same) = (&v.m.tris, cos_same());
    let mut out = HashMap::new();
    for (e, users) in v.uses.iter() {
        let [a, b] = [e.0, e.1].map(|p| number[p as usize]);
        if a == u32::MAX || b == u32::MAX {
            continue;
        }
        let Some([(i, k), (j, l)]) = two_at(&v.m, *e, users) else { continue };
        let normal = |t: u32, k: usize| unit(&tris[t as usize].c[k % 3].normal);
        out.insert(pair(a, b), dot(&normal(i, k), &normal(j, l + 1)) >= same && dot(&normal(i, k + 1), &normal(j, l)) >= same);
    }
    out
}
