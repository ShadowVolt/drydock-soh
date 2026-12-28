// SPDX-License-Identifier: MIT
//! Closes what is left round a bevel's corner: a hole with one closed outline, whatever meets there. The strips' ends are its sides,
//! and where a face just ends, as at a rim, a line. Rounded where that works, else with a low dome, else flat.
//!
//! Rounded and domed are one surface, in more triangles or fewer. It has a top, where a ball would have it that leaves the outline as
//! the strips do, and from every place on the outline an arc runs to it, which leaves in the plane the strip has there and comes in
//! level. So the surface goes on from every strip without an edge, bulges at a corner that sticks out, is hollow at one that turns
//! inwards, and is a saddle where both meet. Where the outline lies on a ball, so does all of it. Three sides of as many segments
//! each, as at most corners, have arcs from side to side instead, of which every point is a mean: along the three lines from the
//! outline's corners to a top a saddle would have creases.
//! Nothing here is ported from the game. Units are feet.

use crate::build::hull::arc::{arc_section, arc_tangents};
use crate::build::hull::bevel::common::{DEG, thin_at};
use crate::build::hull::bevel::cut::segments_meet;
use crate::build::hull::bevel::one::graph::GENTLE_DEG;
use crate::build::hull::bevel::one::strips::LEAST_LIT;
use crate::build::hull::fold::{FACE_FLAT_FT, fitted_plane};
use crate::build::hull::kernel::{Corner, HullMesh, MeshTri, Poly, SNAP_FT, Tri, TriGrid, center, closest_on_tri, edge_crossing, lerp_corner, plane_axes};
use crate::build::hull::refusal::{Caught, Stop, Thin, Turned};
use crate::checks::diagnostics_shape::is_sliver;
use crate::geometry::normals::SMOOTH_CREASE_DEG;
use crate::geometry::rasterise::{FUZZ, fuzzy_eq};
use crate::js::jsmath::{atan2, cos, sin};
use crate::vec3::{Vec2, Vec3, add_scaled, box_of, cross, distance, dot, length as len, lerp, newell, scale, sub, unit_recip as unit, unit_recip_or_zero};

/// How an outline was closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Closed {
    /// As the strips go on.
    Round,
    /// The same surface in a row or two.
    Dome,
    /// Without a new point.
    Flat,
}

/// An outline lies on a ball when none of its points is further off it than this share of the radius.
const BALL_SHARE: f64 = 0.01;
/// An outline of more points than this gets a dome of two rows.
const ONE_ROW: usize = 12;
/// A triangle on the ring that stands further than this off a strip there doubles back at the seam. The strip's normal can't light it,
/// only one this far from the triangle's own.
const STEEP_DEG: f64 = 80.0;
/// The light that comes in from the strips is even, however the triangles lie, but it is only as true as the arcs. A patch has it where
/// it is nowhere further than this from the faces round a new point, else that of the faces, all of it: where the two met, it would be
/// blotched.
const UNTRUE_DEG: f64 = 10.0;
/// A face at the end of a plain edge has the light of neither side of that where it stands further than this off both.
const BETWEEN_DEG: f64 = 60.0;
/// Two faces are lit as one surface where their light is no further apart than the first of these, in degrees, and each by itself from
/// the second on.
const ONE_LIGHT_DEG: [f64; 2] = [1.0, 10.0];
/// A surface's axis leans no further from `up` than to this cosine.
const LEAST_UPRIGHT: f64 = 0.2;
/// Two triangles of a patch that bend further than this at the side they share lie on each other, as good as.
const FOLD_DEG: f64 = 135.0;
/// How many steps the search for a place well inside an outline takes.
const INSIDE_STEPS: usize = 60;

/// Closes an outline. `ring` is its points in order, counterclockwise seen from the side `up` points to; at a corner that turns
/// inwards that is the open side, as everywhere. `up` has to be the ring's own mean direction, its normals summed, each by the length
/// of the sides at it: by the mean of the faces' normals some corners close another way, and some not at all. `lead` is, for the side
/// from each point to the next, the unit direction in which the strip comes in that ends there, None where a face just ends. So where
/// two strips meet in a point it has the lead of the one whose end begins there. A ring's corner has the normal of the strips at it,
/// or, where they end in one point on a sharp edge, of either; its texture places and trailers are all of the one look the new faces
/// get, `look`: inside they are mixed from the ring's.
///
/// The faces have the ring's own points on their outside, so nothing opens, and only their inside is new. A way will do that has no
/// sliver, no triangle turned from `up` by more than 90 degrees and no two that go through each other. The first of them is taken in
/// which no triangle stands more than STEEP_DEG off a strip it touches, else the one in which the fewest do. Points of the ring closer
/// together than SNAP_FT are one for the inside: the triangle on the short side between them is as thin as it must be, and no other.
/// Flat comes last, slivers or not. It is also what a chamfer gets (`round` false), an outline of three points, and the end of a strip
/// that ends alone. An outline that winds so much, between edges that turn inwards and others that don't, that no way faces `up` all over
/// is closed flat too, where the triangles run on in each other without folding back (`folds_back`). A Thin refusal with `fold` where even
/// that is folded: the ring runs through itself, or the wrong way round.
pub(crate) fn close(ring: &[Corner], lead: &[Option<Vec3>], up: &Vec3, round: bool, look: &[u8], what: &str) -> Result<(Vec<Poly>, Closed), Stop> {
    let up = unit(up);
    let whole = Outline::of(ring, lead);
    let middle = center(&ring.iter().map(|c| c.pos).collect::<Vec<Vec3>>());
    if whole.points.len() < 3 {
        return Err(thin_at(middle));
    }
    let plain = whole.is_plain(&up);
    // Seen from `up`, an outline that doesn't cross itself and triangles that all face there: then none of them lies over another.
    let sound = |p: &Patch| p.faces_up(&up) && (plain || !p.crosses());
    let few = whole.joined();
    let mut best: Option<Way> = None;
    if round && few.points.len() > 3 && !few.ends_alone() {
        let (surface, sides) = (Surface::of(&few, &up, what), few.sides());
        let ways: [(Closed, &[[usize; 2]]); 3] = [(Closed::Round, &[]), (Closed::Dome, &[[1, 2]]), (Closed::Dome, &[])];
        for (how, rows) in ways {
            let made = match how {
                Closed::Round => surface.rounded(&sides),
                _ if !rows.is_empty() && few.points.len() <= ONE_ROW => None,
                _ => surface.ringed(&sides, rows),
            };
            let Some(p) = made.filter(Patch::is_thick).map(|p| p.with_joined(&few, &whole)).filter(sound) else { continue };
            let faces: Vec<Vec<usize>> = p.tris.iter().map(|t| t.to_vec()).collect();
            let steep = whole.steep(&p.points, &faces);
            if best.as_ref().is_none_or(|b| steep < b.steep) {
                let (ring, sums) = (whole.points.len(), facing(&p.points, &faces));
                let is_true = |v: usize| !apart(&p.points[v].normal, &sums[v], UNTRUE_DEG);
                let own = if surface.ball.is_some() || (ring..p.own).all(is_true) { p.own } else { ring };
                best = Some(Way { how, steep, points: p.points, own, faces });
            }
            if steep == 0 {
                break;
            }
        }
    }
    if best.as_ref().is_none_or(|b| b.steep > 0) {
        let places: Vec<Vec3> = whole.points.iter().map(|c| c.pos).collect();
        let one = plain && fitted_plane(&places).is_some_and(|p| p.off <= FACE_FLAT_FT && dot(&p.n, &up) > 0.0);
        let flat = Patch { points: whole.points.clone(), own: places.len(), tris: if one { vec![] } else { across(&places, &up) } };
        let winds = || best.is_none() && flat.shapes().any(|t| dot(&newell(&t), &up) > 0.0) && !flat.folds_back() && !flat.crosses();
        if one || sound(&flat) || winds() {
            let faces: Vec<Vec<usize>> = if one { vec![(0..places.len()).collect()] } else { flat.tris.iter().map(|t| t.to_vec()).collect() };
            let steep = whole.steep(&whole.points, &faces);
            if best.as_ref().is_none_or(|b| steep < b.steep) {
                best = Some(Way { how: Closed::Flat, steep, points: flat.points, own: flat.own, faces });
            }
        }
    }
    match best {
        Some(w) => Ok((whole.lit(&w, round, look), w.how)),
        None => Err(Caught::Thin(Thin { p: middle, plan: None, fold: true, folds: vec![], turned: Some(Turned::Patch), cut: false }).into()),
    }
}

/// A way to close an outline.
struct Way {
    how: Closed,
    /// How many of its faces stand steep on a strip.
    steep: usize,
    /// The outline's points, then new ones; the first `own` of them are lit by their normals, the others by the faces round them.
    points: Vec<Corner>,
    own: usize,
    faces: Vec<Vec<usize>>,
}

/// A face's area, along its normal.
fn area_of(points: &[Corner], face: &[usize]) -> Vec3 {
    newell(&face.iter().map(|v| points[*v].pos).collect::<Vec<Vec3>>())
}

/// For each point the way the faces round it face together. Each counts by its angle there, not by its size: where small ones meet a
/// large one, that would light the point alone.
fn facing(points: &[Corner], faces: &[Vec<usize>]) -> Vec<Vec3> {
    let mut sums = vec![[0.0; 3]; points.len()];
    for f in faces {
        let (n, normal) = (f.len(), unit(&area_of(points, f)));
        for (k, &v) in f.iter().enumerate() {
            let to = |k: usize| sub(&points[f[k % n]].pos, &points[v].pos);
            let (a, b) = (to(k + 1), to(k + n - 1));
            sums[v] = add_scaled(&sums[v], &normal, atan2(len(&cross(&a, &b)), dot(&a, &b)));
        }
    }
    sums
}

/// Whether two directions are further than `deg` apart.
fn apart(a: &Vec3, b: &Vec3, deg: f64) -> bool {
    !(dot(a, b) >= cos(deg * DEG) * len(a) * len(b))
}

/// `v` without what of it runs along the unit `n`.
pub(crate) fn square(v: &Vec3, n: &Vec3) -> Vec3 {
    add_scaled(v, n, -dot(v, n))
}

/// The unit `normal`, or, where it is further than STEEP_DEG from the unit normal of a face, the nearest to it that isn't.
pub(crate) fn lighting(normal: &Vec3, face: &Vec3) -> Vec3 {
    if !apart(normal, face, STEEP_DEG) {
        return *normal;
    }
    let aside = unit_recip_or_zero(&square(normal, face));
    unit(&add_scaled(&scale(face, cos(STEEP_DEG * DEG)), &aside, sin(STEEP_DEG * DEG)))
}

/// How much two faces are lit as one surface at a place they share, by the light of each there: 1 where it is the same, 0 where they are
/// as far apart as at an edge that was to be seen.
pub(crate) fn as_one(a: &Vec3, b: &Vec3) -> f64 {
    let [one, two] = ONE_LIGHT_DEG;
    let deg = atan2(len(&cross(a, b)), dot(a, b)) / DEG;
    if *a == [0.0; 3] || *b == [0.0; 3] { 0.0 } else { ((two - deg) / (two - one)).clamp(0.0, 1.0) }
}

/// Lights a patch as the surface was before. `ring` has the places on its outline where strips end that are lit so, each with that
/// light. All else gets the light of the nearest place of the triangles that were round the corner `v` in `m`, `round`, as far as these
/// were lit as one at the corner, and not from behind the patch.
pub(crate) fn light_as_before(patch: &mut [Poly], ring: &[(Vec3, Vec3)], m: &HullMesh, round: &[u32], v: u32) {
    let fan: Vec<(&MeshTri, Tri)> = round.iter().map(|t| &m.tris[*t as usize]).map(|t| (t, t.v.map(|v| m.pos[v as usize]))).collect();
    let own: Vec<Vec3> = fan.iter().map(|x| x.0).flat_map(|t| t.v.iter().zip(&t.c).filter(|x| *x.0 == v).map(|x| unit_recip_or_zero(&x.1.normal))).collect();
    let part = own.iter().map(|n| as_one(&own[0], n)).fold(1.0, f64::min);
    for c in patch.iter_mut().flat_map(|p| &mut p.corners) {
        if let Some((_, light)) = ring.iter().find(|x| fuzzy_eq(&x.0, &c.pos)) {
            c.normal = *light;
        } else if part > 0.0 {
            let places = fan.iter().map(|(t, at)| (*t, at, closest_on_tri(&c.pos, at)));
            let nearest = places.min_by(|a, b| distance(&a.2, &c.pos).total_cmp(&distance(&b.2, &c.pos)));
            if let Some((t, at, p)) = nearest {
                let [a, b, d] = at.each_ref().map(|q| sub(q, &p));
                let parts = [cross(&b, &d), cross(&d, &a), cross(&a, &b)].map(|x| len(&x));
                let light = (0..3).fold([0.0; 3], |sum, k| add_scaled(&sum, &unit_recip_or_zero(&t.c[k].normal), parts[k]));
                let light = unit_recip_or_zero(&lerp(&c.normal, &unit_recip_or_zero(&light), part));
                c.normal = if dot(&light, &c.normal) > LEAST_LIT { light } else { c.normal };
            }
        }
    }
}

/// `v` as a mirror square to the unit `n` shows it: what an arc of a circle over a chord along `n` has at one end, it has so at the other.
fn mirrored(v: &Vec3, n: &Vec3) -> Vec3 {
    add_scaled(v, n, -2.0 * dot(v, n))
}

/// Whether two sides of an outline are one strip's, or both none's.
fn alike(a: &Option<Vec3>, b: &Option<Vec3>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => dot(a, b) >= cos(GENTLE_DEG * DEG),
        (a, b) => a.is_none() && b.is_none(),
    }
}

/// A side of an outline: its first point, and in how many segments it goes to the next side's.
type Side = (usize, usize);

/// An outline to close.
struct Outline {
    points: Vec<Corner>,
    /// The lead of the side from each point to the next.
    lead: Vec<Option<Vec3>>,
    /// Which points of the ring, or of the outline it was joined from, these are.
    was: Vec<usize>,
}

impl Outline {
    /// The ring, each place once.
    fn of(ring: &[Corner], lead: &[Option<Vec3>]) -> Outline {
        let n = ring.len();
        let was: Vec<usize> = (0..n).filter(|i| !fuzzy_eq(&ring[*i].pos, &ring[(i + 1) % n].pos)).collect();
        Outline { points: was.iter().map(|i| ring[*i].clone()).collect(), lead: was.iter().map(|i| lead[*i]).collect(), was }
    }

    fn after(&self, i: usize) -> usize {
        (i + 1) % self.points.len()
    }

    fn before(&self, i: usize) -> usize {
        (i + self.points.len() - 1) % self.points.len()
    }

    /// How long the side from point i to the next is.
    fn long(&self, i: usize) -> f64 {
        distance(&self.points[i].pos, &self.points[self.after(i)].pos)
    }

    /// The outline without the points closer than SNAP_FT to the one before.
    fn joined(&self) -> Outline {
        let far = |i: usize, j: usize| distance(&self.points[i].pos, &self.points[j].pos) >= SNAP_FT;
        let mut was = vec![0];
        for i in 1..self.points.len() {
            if far(was[was.len() - 1], i) {
                was.push(i);
            }
        }
        while was.len() > 1 && !far(was[was.len() - 1], 0) {
            was.pop();
        }
        // A side in place of several is the strip's that has the longest of them.
        let longest = |k: usize| (was[k]..was.get(k + 1).copied().unwrap_or(self.points.len())).max_by(|i, j| self.long(*i).total_cmp(&self.long(*j)));
        let lead = (0..was.len()).map(|k| longest(k).and_then(|i| self.lead[i])).collect();
        Outline { points: was.iter().map(|i| self.points[*i].clone()).collect(), lead, was }
    }

    /// Its sides, one for each strip and one for each line between strips. Where fewer than two can be told apart, as at a thin point
    /// whose strips run nearly alike, four places spread over it stand for the corners.
    fn sides(&self) -> Vec<Side> {
        let n = self.points.len();
        let mut from: Vec<usize> = (0..n).filter(|i| !alike(&self.lead[self.before(*i)], &self.lead[*i])).collect();
        if from.len() < 2 {
            let k = n.min(4);
            from = (0..k).map(|j| j * n / k).collect();
        }
        (0..from.len()).map(|j| (from[j], (from[(j + 1) % from.len()] + n - from[j] - 1) % n + 1)).collect()
    }

    /// Whether at most one strip ends here, the rest being where faces end.
    fn ends_alone(&self) -> bool {
        let strips = (0..self.points.len()).filter(|i| self.lead[*i].is_some() && !alike(&self.lead[self.before(*i)], &self.lead[*i])).count();
        self.lead.contains(&None) && strips < 2
    }

    /// For each point, whether its normal is that of every strip there: not where no strip comes in, nor where two end in one point on
    /// a sharp edge, whose normal can be only one's.
    fn held(&self) -> Vec<bool> {
        let strips = |i: usize| [self.lead[self.before(i)], self.lead[i]];
        let suits = |i: usize| strips(i).iter().flatten().all(|l| dot(l, &self.points[i].normal).abs() < sin(GENTLE_DEG * DEG));
        (0..self.points.len()).map(|i| strips(i) != [None; 2] && suits(i)).collect()
    }

    /// Whether, seen from `up`, it doesn't cross or touch itself.
    fn is_plain(&self, up: &Vec3) -> bool {
        let (n, [x, y]) = (self.points.len(), plane_axes(up));
        let at: Vec<Vec2> = self.points.iter().map(|c| [dot(&c.pos, &x), dot(&c.pos, &y)]).collect();
        let beside = |i: usize, j: usize| j == i + 1 || (i == 0 && j == n - 1);
        !(0..n).any(|i| (i + 1..n).any(|j| !beside(i, j) && segments_meet(&at[i], &at[self.after(i)], &at[j], &at[self.after(j)])))
    }

    /// How the strip whose end is the side from point i to the next faces at both, by which points are `held`; None where no strip comes
    /// in. At a point on a sharp edge, whose normal may be another strip's, as the circle over the side has it from the other end.
    fn faces_at(&self, held: &[bool], i: usize) -> Option<[Vec3; 2]> {
        let j = self.after(i);
        let (a, b) = (&self.points[i], &self.points[j]);
        if self.lead[i].is_none() || !(held[i] || held[j]) {
            return None;
        }
        let way = unit(&sub(&b.pos, &a.pos));
        let n = if held[i] { a.normal } else { mirrored(&b.normal, &way) };
        let o = if held[j] { b.normal } else { mirrored(&a.normal, &way) };
        Some([n, o])
    }

    /// Where a sharp edge that isn't beveled comes up to point i, the light on either side of it, the two further apart than
    /// SMOOTH_CREASE_DEG. Between two strips it is how these face there. Where one ends beside a face that has none it is how that strip does,
    /// and how the new face over that side lies, `faces` being all of them with how they face.
    fn beside_plain(&self, held: &[bool], i: usize, faces: &[(&Vec<usize>, Vec3)]) -> Option<[Vec3; 2]> {
        let (j, k) = (self.before(i), self.after(i));
        let sides = if self.lead[j].is_some() != self.lead[i].is_some() {
            let bare = if self.lead[i].is_some() { [j, i] } else { [i, k] };
            let over = faces.iter().find(|(f, _)| bare.iter().all(|v| f.contains(v)))?;
            [self.points[i].normal, over.1]
        } else if held[i] {
            return None;
        } else {
            [self.faces_at(held, j)?[1], self.faces_at(held, i)?[0]]
        };
        Some(sides).filter(|[a, b]| apart(a, b, SMOOTH_CREASE_DEG))
    }

    /// How many faces over `points`, which begin with this outline's own, stand further than STEEP_DEG off a strip they touch.
    fn steep(&self, points: &[Corner], faces: &[Vec<usize>]) -> usize {
        let held = self.held();
        let on = |f: &Vec<usize>| {
            let area = area_of(points, f);
            f.iter().any(|v| held.get(*v) == Some(&true) && apart(&self.points[*v].normal, &area, STEEP_DEG))
        };
        faces.iter().filter(|f| on(f)).count()
    }

    /// A way's faces, each lit by its corners' normals, or as near to them as it can be. A corner without one, or whose normal isn't the
    /// surface's, takes that of the faces there: at the end of a strip that ends alone, which is an edge, further than STEEP_DEG from one
    /// of them; where no strip comes in, a crease away from them. Where a sharp edge comes up beside the end of a strip, or between two
    /// (`beside_plain`), each face has the light of the side it faces as, or that of all faces there if it faces like neither: so the edge
    /// goes on into the corner and fades out. A chamfer's faces are lit flat.
    fn lit(&self, way: &Way, round: bool, look: &[u8]) -> Vec<Poly> {
        let normals: Vec<Vec3> = way.faces.iter().map(|f| unit(&area_of(&way.points, f))).collect();
        let mut off: Vec<bool> = (0..way.points.len()).map(|v| v >= way.own).collect();
        if self.ends_alone() {
            for (f, face) in way.faces.iter().zip(&normals) {
                f.iter().for_each(|v| off[*v] |= apart(&way.points[*v].normal, face, STEEP_DEG));
            }
        }
        let (sums, held) = (facing(&way.points, &way.faces), self.held());
        for (v, held) in held.iter().enumerate() {
            off[v] |= !held && apart(&way.points[v].normal, &sums[v], SMOOTH_CREASE_DEG);
        }
        let faces: Vec<(&Vec<usize>, Vec3)> = way.faces.iter().zip(normals.iter().copied()).collect();
        let plain: Vec<Option<[Vec3; 2]>> = (0..held.len()).map(|v| self.beside_plain(&held, v, &faces)).collect();
        let poly = |(f, face): (&Vec<usize>, &Vec3)| {
            let nearer = |a: Vec3, b: Vec3| if dot(&a, face) >= dot(&b, face) { a } else { b };
            let normal = |v: usize| match (round, off[v], plain.get(v).copied().flatten()) {
                (false, ..) => *face,
                (_, _, Some([a, b])) => {
                    let own = nearer(a, b);
                    lighting(&if apart(&own, face, BETWEEN_DEG) { nearer(own, unit(&sums[v])) } else { own }, face)
                }
                (_, true, _) => lighting(&unit(&sums[v]), face),
                _ => lighting(&way.points[v].normal, face),
            };
            Poly { corners: f.iter().map(|v| Corner { normal: normal(*v), ..way.points[*v].clone() }).collect(), attr: look.to_vec() }
        };
        way.faces.iter().zip(&normals).map(poly).collect()
    }
}

/// `middle`, or, where it lies outside the outline or near its edge as seen from `up`, a place from where all of the outline is seen
/// with the most room to the lines its sides lie on.
fn well_inside(o: &Outline, middle: Vec3, up: &Vec3) -> Vec3 {
    let mut walls: Vec<(Vec3, Vec3)> = vec![];
    let mut wide = 0.0_f64;
    for (i, c) in o.points.iter().enumerate() {
        let way = square(&sub(&o.points[o.after(i)].pos, &c.pos), up);
        wide = wide.max(distance(&c.pos, &middle));
        if len(&way) > 0.0 {
            walls.push((unit(&cross(up, &way)), c.pos));
        }
    }
    // The wall with the least room, and the way off it.
    let least = |p: &Vec3| walls.iter().fold((f64::INFINITY, [0.0; 3]), |least, (n, q)| {
        let room = dot(n, &sub(p, q));
        if room < least.0 { (room, *n) } else { least }
    });
    let here = least(&middle);
    let (mut at, mut off, mut best) = (middle, here.1, (here.0, middle));
    for k in 1..=INSIDE_STEPS {
        at = add_scaled(&at, &off, wide * 0.4 / k as f64);
        let (room, way) = least(&at);
        off = way;
        if room > best.0 {
            best = (room, at);
        }
    }
    if here.0 >= best.0 / 2.0 { middle } else { best.1 }
}

/// A ball: its middle, and its radius, below 0 where its hollow side is the surface.
type Ball = (Vec3, f64);

/// The place on a ball nearest to `p`, and the way the surface faces there.
fn onto(&(middle, r): &Ball, p: &Vec3) -> (Vec3, Vec3) {
    let normal = scale(&unit(&sub(p, &middle)), r.signum());
    (add_scaled(&middle, &normal, r), normal)
}

/// The surface over an outline.
struct Surface<'a> {
    outline: &'a Outline,
    held: Vec<bool>,
    /// Its top, whose normal is its axis.
    top: Corner,
    ball: Option<Ball>,
    /// The planes of the faces and strips at the outline that have all of it on one side, each by a point and the way to the other.
    walls: Vec<(Vec3, Vec3)>,
    what: &'a str,
}

impl<'a> Surface<'a> {
    fn of(outline: &'a Outline, up: &Vec3, what: &'a str) -> Surface<'a> {
        let (n, held) = (outline.points.len(), outline.held());
        // Each point counts by how much of the outline it stands for.
        let shares: Vec<f64> = (0..n).map(|i| (outline.long(i) + outline.long(outline.before(i))) / 2.0).collect();
        let all: f64 = shares.iter().sum();
        let (mut middle, mut axis) = ([0.0; 3], [0.0; 3]);
        for (i, c) in outline.points.iter().enumerate() {
            middle = add_scaled(&middle, &c.pos, shares[i] / all);
            if held[i] {
                axis = add_scaled(&axis, &c.normal, shares[i]);
            }
        }
        let middle = well_inside(outline, middle, up);
        let axis = Some(unit_recip_or_zero(&axis)).filter(|a| dot(a, up) > LEAST_UPRIGHT).unwrap_or(*up);
        // How high over the middle an arc of a circle would come that leaves each point as the strip does and arrives level.
        let (mut high, mut counted) = (0.0, 0.0);
        for (i, c) in outline.points.iter().enumerate().filter(|(i, _)| held[*i]) {
            let (to, steep) = (sub(&c.pos, &middle), dot(&c.normal, &axis));
            let own = dot(&to, &axis);
            if steep > -0.5 {
                high += shares[i] * (own + (dot(&to, &c.normal) - own * steep) / (1.0 + steep));
                counted += shares[i];
            }
        }
        let place = if counted > 0.0 { add_scaled(&middle, &axis, high / counted) } else { middle };
        let ball = ball_of(outline, &held);
        let (pos, normal) = ball.as_ref().map_or((place, axis), |b| onto(b, &place));
        // Its picture place and trailer are the ring's mean.
        let mean = outline.points.iter().enumerate().skip(1).fold(outline.points[0].clone(), |m, (i, c)| lerp_corner(&m, c, 1.0 / (i + 1) as f64));
        let wall = |c: &Corner| {
            let highs: Vec<f64> = outline.points.iter().map(|p| dot(&sub(&p.pos, &c.pos), &c.normal)).collect();
            let way = if highs.iter().all(|h| *h <= FUZZ) { 1.0 } else if highs.iter().all(|h| *h >= -FUZZ) { -1.0 } else { return None };
            Some((c.pos, scale(&c.normal, way)))
        };
        let walls = if ball.is_some() { vec![] } else { outline.points.iter().zip(&held).filter(|(_, held)| **held).filter_map(|(c, _)| wall(c)).collect() };
        let mut surface = Surface { outline, held, top: Corner { pos, normal, ..mean }, ball, walls, what };
        surface.top.pos = surface.kept(&pos);
        surface
    }

    /// A place of the surface, set back onto a wall it lies past: an outer corner only takes away, and stands over none of its faces.
    fn kept(&self, p: &Vec3) -> Vec3 {
        // What is set back onto one may still lie past the next.
        (0..2).flat_map(|_| &self.walls).fold(*p, |p, (at, out)| {
            let past = dot(&sub(&p, at), out);
            if past > 0.0 { add_scaled(&p, out, -past) } else { p }
        })
    }

    /// The place `k` of `of` parts of the way from the outline's point `i` to the next, and the strip's normal there, None where none
    /// comes in.
    fn on_edge(&self, i: usize, [k, of]: [usize; 2]) -> Option<(Vec3, Option<Vec3>)> {
        let j = self.outline.after(i);
        let (a, b) = (&self.outline.points[i], &self.outline.points[j]);
        if k == 0 {
            return Some((a.pos, self.held[i].then_some(a.normal)));
        }
        let (share, along) = (k as f64 / of as f64, sub(&b.pos, &a.pos));
        let Some([n, o]) = self.outline.faces_at(&self.held, i) else { return Some((lerp(&a.pos, &b.pos, share), None)) };
        let ps = arc_section(&a.pos, &square(&along, &n), &b.pos, &scale(&square(&along, &o), -1.0), of as f64, Some(self.what)).ok()?;
        Some((ps[k], Some(unit(&lerp(&n, &o, share)))))
    }

    /// The texture place and trailer `share` of the way to the top from the place on_edge gives, as a corner.
    fn mixed(&self, i: usize, [k, of]: [usize; 2], share: f64) -> Corner {
        let i = i % self.outline.points.len();
        let edge = lerp_corner(&self.outline.points[i], &self.outline.points[self.outline.after(i)], k as f64 / of as f64);
        lerp_corner(&edge, &self.top, share)
    }

    /// The surface's corner `row` of `rows` parts of the way to the top from the place on_edge gives, lit as the ball is there, or as
    /// the light goes over from the strip's to the top's, square to the arc.
    fn at(&self, i: usize, part: [usize; 2], [row, rows]: [usize; 2]) -> Option<Corner> {
        let (p, lit) = self.on_edge(i % self.outline.points.len(), part)?;
        let (top, axis) = (&self.top.pos, &self.top.normal);
        let to = sub(top, &p);
        let back = square(&scale(&to, -1.0), axis);
        // Where no strip comes in, the arc of a circle that arrives level leaves as it will.
        let leave = lit.map_or_else(|| mirrored(&back, &unit(&to)), |n| square(&to, &n));
        let place = arc_section(&p, &leave, top, &back, rows as f64, Some(self.what)).ok()?[row];
        let mixed = self.mixed(i, part, row as f64 / rows as f64);
        Some(match &self.ball {
            Some(b) => {
                let (pos, normal) = onto(b, &place);
                Corner { pos, normal, ..mixed }
            }
            None => {
                let way = arc_tangents(&p, &leave, top, &back, rows as f64, Some(self.what)).ok()?[row];
                let between = lit.map_or(*axis, |n| unit(&lerp(&n, axis, row as f64 / rows as f64)));
                Corner { pos: self.kept(&place), normal: unit(&square(&between, &way)), ..mixed }
            }
        })
    }

    /// The surface in as many rows as half the longest side has segments, or as many as there is room for in its narrowest place.
    fn rounded(&self, sides: &[Side]) -> Option<Patch> {
        let most = sides.iter().map(|s| s.1).max()?;
        if sides.len() == 3 && sides.iter().all(|s| s.1 == most) {
            return self.three_sided(sides, most);
        }
        let n = self.outline.points.len();
        let near = self.outline.points.iter().fold(f64::INFINITY, |least, c| least.min(distance(&c.pos, &self.top.pos)));
        let step = (0..n).map(|i| self.outline.long(i)).sum::<f64>() / n as f64;
        let room = ((near / step).round() as usize).max(1);
        let rows: Vec<[usize; 2]> = if 2 * room >= most { (1..most.div_ceil(2)).map(|r| [2 * r, most]).collect() } else { (1..room).map(|r| [r, room]).collect() };
        self.ringed(sides, &rows)
    }

    /// The arcs across three sides in `s` segments each: for each corner, by how many segments they are from the side across from it, those
    /// from the side that begins at the corner to the one that ends there. They leave both as the strips run.
    fn arcs(&self, sides: &[Side], s: usize) -> Option<Vec<Vec<Vec<Vec3>>>> {
        let on = |side: usize, k: usize| {
            let at = (sides[side].0 + k) % self.outline.points.len();
            (self.outline.points[at].pos, self.outline.faces_at(&self.held, at).map(|f| f[0]))
        };
        let arc = |corner: usize, deep: usize| {
            let ((p, n), (q, o)) = (on(corner, s - deep), on((corner + 2) % 3, deep));
            let to = sub(&q, &p);
            let along = |n: Option<Vec3>| n.map_or(to, |n| square(&to, &n));
            arc_section(&p, &along(n), &q, &scale(&along(o), -1.0), (s - deep) as f64, Some(self.what)).ok()
        };
        // At 0 it would be the side across itself, which nobody asks for: so no arc begins or ends at a side's last point.
        let of = |corner: usize| (0..s).map(|deep| if deep == 0 { Some(vec![]) } else { arc(corner, deep) }).collect::<Option<Vec<Vec<Vec3>>>>();
        (0..3).map(of).collect()
    }

    /// Three sides in `s` segments each, as at a box's corner: a grid of triangles, a row from the first corner on for each segment. On
    /// a ball its points are the surface's; else each is the mean of the three arcs from side to side that go through it, one for
    /// each corner, by the square of its distance from the side across, on which that arc knows nothing of the strip, and has no normal.
    fn three_sided(&self, sides: &[Side], s: usize) -> Option<Patch> {
        let n = self.outline.points.len();
        let arcs = if self.ball.is_some() { None } else { Some(self.arcs(sides, s)?) };
        let (mut points, mut tris) = (self.outline.points.clone(), vec![]);
        let mut last: Vec<usize> = vec![];
        for i in 0..=s {
            let mut row = vec![];
            for k in 0..=i {
                // How many segments the point is from the side across from each corner. The least of them says how far inside it is, the
                // others where on the outline its arc begins.
                let from = [s - i, i - k, k];
                let deep = from[0].min(from[1]).min(from[2]);
                let (side, on) = if from[2] == deep { (0, from[1]) } else if from[0] == deep { (1, from[2]) } else { (2, from[0]) };
                let (start, on, across) = (sides[side].0, on - deep, s - 3 * deep);
                if deep == 0 {
                    row.push((start + on) % n);
                    continue;
                }
                let (edge, part) = (start + on * s / across.max(1), [on * s % across.max(1), across.max(1)]);
                points.push(match &arcs {
                    None if across == 0 => self.top.clone(),
                    None => self.at(edge, part, [3 * deep, s])?,
                    Some(arcs) => {
                        let share = |c: usize| (from[c] * from[c]) as f64;
                        let sum = (0..3).fold([0.0; 3], |sum, c| add_scaled(&sum, &arcs[c][from[c]][from[(c + 2) % 3]], share(c)));
                        let pos = self.kept(&scale(&sum, 1.0 / (0..3).map(share).sum::<f64>()));
                        Corner { pos, ..self.mixed(edge, part, (3 * deep) as f64 / s as f64) }
                    }
                });
                row.push(points.len() - 1);
            }
            tris.extend((0..last.len()).map(|k| [last[k], row[k], row[k + 1]]));
            tris.extend((1..last.len()).map(|k| [last[k - 1], row[k], last[k]]));
            last = row;
        }
        Some(Patch { own: if arcs.is_none() { points.len() } else { n }, points, tris })
    }

    /// Any sides: rings inside each other, one at each of `rows` (its part of the way to the top), each with a block of triangles to
    /// the one before for every side, and the last joined to the top. A side has fewer segments the shorter it gets.
    fn ringed(&self, sides: &[Side], rows: &[[usize; 2]]) -> Option<Patch> {
        let n = self.outline.points.len();
        let (mut points, mut tris) = (self.outline.points.clone(), vec![]);
        let mut last: Vec<Vec<usize>> = sides.iter().map(|(from, s)| (0..=*s).map(|k| (from + k) % n).collect()).collect();
        for &[row, of] in rows {
            let mut put = |i: usize, part: [usize; 2]| {
                points.push(self.at(i, part, [row, of])?);
                Some(points.len() - 1)
            };
            let corners = sides.iter().map(|side| put(side.0, [0, 1])).collect::<Option<Vec<usize>>>()?;
            for (j, (from, s)) in sides.iter().enumerate() {
                let fewer = ((2 * s * (of - row) + of) / (2 * of)).max(1);
                let mut side = vec![corners[j]];
                for k in 1..fewer {
                    side.push(put(from + k * s / fewer, [k * s % fewer, fewer])?);
                }
                side.push(corners[(j + 1) % corners.len()]);
                between(&last[j], &side, &mut tris);
                last[j] = side;
            }
        }
        points.push(self.top.clone());
        let top = points.len() - 1;
        tris.extend(last.iter().flat_map(|side| side.windows(2).map(|w| [w[0], w[1], top])));
        Some(Patch { own: points.len(), points, tris })
    }
}

/// The triangles between two rows, the second to the left of the first, each step on the row whose next segment's middle comes first.
fn between(a: &[usize], b: &[usize], tris: &mut Vec<[usize; 3]>) {
    let (na, nb) = (a.len() - 1, b.len() - 1);
    let (mut i, mut j) = (0, 0);
    while i < na || j < nb {
        if j == nb || (i < na && (2 * i + 1) * nb <= (2 * j + 1) * na) {
            tris.push([a[i], a[i + 1], b[j]]);
            i += 1;
        } else {
            tris.push([a[i], b[j + 1], b[j]]);
            j += 1;
        }
    }
}

/// The ball an outline lies on with its normals; None where it lies on none, or a face ends at it.
fn ball_of(o: &Outline, held: &[bool]) -> Option<Ball> {
    if held.contains(&false) || o.lead.contains(&None) {
        return None;
    }
    let mean = |f: fn(&Corner) -> Vec3| center(&o.points.iter().map(f).collect::<Vec<Vec3>>());
    let (p, n) = (mean(|c| c.pos), mean(|c| c.normal));
    // Each point is the middle and r times its normal, as nearly as can be.
    let (mut along, mut spread) = (0.0, 0.0);
    for c in &o.points {
        let turned = sub(&c.normal, &n);
        along += dot(&sub(&c.pos, &p), &turned);
        spread += dot(&turned, &turned);
    }
    let r = along / spread;
    let middle = add_scaled(&p, &n, -r);
    let on = |c: &Corner| distance(&c.pos, &add_scaled(&middle, &c.normal, r)) <= BALL_SHARE * r.abs();
    (r.is_finite() && r != 0.0 && o.points.iter().all(on)).then_some((middle, r))
}

/// An outline's points and new ones after them, and the triangles over them, counterclockwise seen from outside.
struct Patch {
    points: Vec<Corner>,
    /// How many of the points, from the first on, have a normal of their own.
    own: usize,
    tris: Vec<[usize; 3]>,
}

/// How many times too low a triangle is, if it is a sliver, less one; 0 for any other.
pub(crate) fn thinness([a, b, c]: &Tri) -> f64 {
    let longest = distance(a, b).max(distance(b, c)).max(distance(c, a));
    let lowest = len(&cross(&sub(b, a), &sub(c, a))) / longest;
    if is_sliver(lowest, longest) { SNAP_FT / lowest - 1.0 } else { 0.0 }
}

impl Patch {
    fn shapes(&self) -> impl Iterator<Item = Tri> + '_ {
        self.tris.iter().map(|t| t.map(|v| self.points[v].pos))
    }

    /// Whether none of its triangles is a sliver.
    fn is_thick(&self) -> bool {
        self.shapes().all(|t| thinness(&t) == 0.0)
    }

    /// Whether all of its triangles face `up`, by less than 90 degrees.
    fn faces_up(&self, up: &Vec3) -> bool {
        self.shapes().all(|[a, b, c]| dot(&cross(&sub(&b, &a), &sub(&c, &a)), up) > 0.0)
    }

    /// Whether two triangles that share a side inside it lie nearly on each other, or one has no area.
    fn folds_back(&self) -> bool {
        let normals: Vec<Vec3> = self.shapes().map(|t| unit_recip_or_zero(&newell(&t))).collect();
        let shared = |a: &[usize; 3], b: &[usize; 3]| a.iter().filter(|v| b.contains(v)).count() == 2;
        let folded = |(i, n): (usize, &Vec3)| *n == [0.0; 3] || (0..i).any(|j| shared(&self.tris[i], &self.tris[j]) && dot(n, &normals[j]) < cos(FOLD_DEG * DEG));
        normals.iter().enumerate().any(folded)
    }

    /// Whether any two of its triangles go through each other.
    fn crosses(&self) -> bool {
        let shapes: Vec<Tri> = self.shapes().collect();
        let grid = TriGrid::new(&shapes);
        shapes.iter().any(|t| {
            let near = box_of(t).map(|b| grid.near(&b.min, &b.max)).unwrap_or_default();
            near.iter().any(|j| (0..3).any(|k| edge_crossing(&t[k], &t[(k + 1) % 3], &shapes[*j as usize]).is_some()))
        })
    }

    /// The patch over `few` as one over `whole`, which it was joined from: the triangle on a side that stands for several is cut to them.
    fn with_joined(self, few: &Outline, whole: &Outline) -> Patch {
        let (n, k) = (whole.points.len(), few.points.len());
        if k == n {
            return self;
        }
        let name = |v: usize| if v < k { few.was[v] } else { n + v - k };
        // How many of the whole outline's sides an edge stands for.
        let stands_for = |t: &[usize; 3], e: usize| {
            let (a, b) = (t[e], t[(e + 1) % 3]);
            let next = few.was.binary_search(&a).ok().map(|i| few.was[(i + 1) % k]);
            if next == Some(b) { (b + n - a) % n } else { 1 }
        };
        let (mut todo, mut tris) = (self.tris.iter().map(|t| t.map(name)).collect::<Vec<[usize; 3]>>(), vec![]);
        while let Some(t) = todo.pop() {
            match (0..3).find(|e| stands_for(&t, *e) > 1) {
                Some(e) => todo.extend((0..stands_for(&t, e)).map(|i| [(t[e] + i) % n, (t[e] + i + 1) % n, t[(e + 2) % 3]])),
                None => tris.push(t),
            }
        }
        Patch { points: whole.points.iter().chain(&self.points[k..]).cloned().collect(), own: self.own + n - k, tris }
    }
}

/// What a way to close an outline without a new point costs: triangles turned from `up`, then slivers, each by how many times it is
/// too low, then its area. So where slivers must be, none is as thin as a hair.
type Cost = (u32, f64, f64);

/// The triangles from side to side of an outline, with no new point, that cost least: each stretch of it is closed over the side
/// from its last point to its first with the best third point between them.
fn across(at: &[Vec3], up: &Vec3) -> Vec<[usize; 3]> {
    let n = at.len();
    let mut best: Vec<Cost> = vec![(0, 0.0, 0.0); n * n];
    let mut third = vec![0; n * n];
    for gap in 2..n {
        for i in 0..n - gap {
            let j = i + gap;
            (best[i * n + j], third[i * n + j]) = ((u32::MAX, 0.0, 0.0), i + 1);
            for k in i + 1..j {
                let (l, r) = (best[i * n + k], best[k * n + j]);
                let mut cost = (l.0 + r.0, l.1 + r.1, l.2 + r.2);
                if cost >= best[i * n + j] {
                    continue;
                }
                let t = [at[i], at[k], at[j]];
                let area = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
                cost.0 += u32::from(!(dot(&area, up) > 0.0));
                cost.1 += thinness(&t);
                cost.2 += len(&area);
                if cost < best[i * n + j] {
                    best[i * n + j] = cost;
                    third[i * n + j] = k;
                }
            }
        }
    }
    let (mut out, mut todo) = (vec![], vec![(0, n - 1)]);
    while let Some((i, j)) = todo.pop() {
        if j - i > 1 {
            let k = third[i * n + j];
            out.push([i, k, j]);
            todo.extend([(k, j), (i, k)]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::diagnostics_shape::is_sliver;
    use crate::build::hull::kernel::{SNAP_FT, edge_crossing, face_faults, faces_from_corners, triangles_meet};
    use crate::build::hull::refusal::Caught;
    use crate::geometry::rasterise::{Tri, mesh_tris};
    use crate::js::jsmath::{acos, cos, sin};
    use crate::vec3::{add, add_scaled, cross, distance, dot, length, same_point, scale, sub, unit_recip as unit};

    const X: Vec3 = [1.0, 0.0, 0.0];
    const Y: Vec3 = [0.0, 1.0, 0.0];
    const Z: Vec3 = [0.0, 0.0, 1.0];

    /// A ring made by hand, side by side.
    #[derive(Clone, Default)]
    struct Ring {
        ring: Vec<Corner>,
        lead: Vec<Option<Vec3>>,
    }

    /// A new corner of a face: its place and the face's normal.
    type Own = (Vec3, Vec3);

    impl Ring {
        fn put(&mut self, pos: Vec3, normal: Vec3, lead: Option<Vec3>) {
            self.ring.push(Corner { pos, uv: [pos[0] - pos[2], pos[1]], normal, extra: vec![0] });
            self.lead.push(lead);
        }

        /// The end of the strip on the edge that leaves the corner along `e`, from one face's new corner to the other's, less the last
        /// point: the circle that runs into both faces, its points spread evenly along the strip from the first corner to the second.
        fn strip(mut self, e: Vec3, from: Own, to: Own, steps: usize) -> Ring {
            let e = unit(&e);
            let (s, t) = (dot(&from.0, &e), dot(&to.0, &e));
            let (a, b) = (add_scaled(&from.0, &e, -s), add_scaled(&to.0, &e, -t));
            let (n, o) = (from.1, to.1);
            let r = dot(&sub(&a, &b), &sub(&n, &o)) / dot(&sub(&n, &o), &sub(&n, &o));
            let (middle, turn) = (add_scaled(&a, &n, -r), acos(dot(&n, &o)));
            self.put(from.0, n, Some(scale(&e, -1.0)));
            for k in 1..steps {
                let f = k as f64 / steps as f64;
                let normal = scale(&add(&scale(&n, sin((1.0 - f) * turn)), &scale(&o, sin(f * turn))), 1.0 / sin(turn));
                self.put(add_scaled(&add_scaled(&middle, &normal, r), &e, s + (t - s) * f), normal, Some(scale(&e, -1.0)));
            }
            self
        }

        /// A line over faces, where no strip comes in.
        fn line(mut self, points: &[Own]) -> Ring {
            points.iter().for_each(|(p, n)| self.put(*p, *n, None));
            self
        }

        fn close(&self, up: Vec3, round: bool) -> Result<(Vec<Poly>, Closed), Stop> {
            close(&self.ring, &self.lead, &up, round, &[7], "test")
        }

        /// Closed, and sound: the triangles and how they were made.
        fn closed(&self, up: Vec3, round: bool) -> (Vec<Tri>, Vec<Poly>, Closed) {
            let (polys, how) = self.close(up, round).unwrap_or_else(|_| panic!("refused"));
            assert!(polys.iter().all(|p| p.attr == [7] && p.corners.iter().all(|c| c.extra == [0] && (length(&c.normal) - 1.0).abs() < 1e-9)));
            let faces = faces_from_corners(&polys, "test").unwrap_or_else(|e| panic!("{}", e.message));
            // Stored clockwise.
            let tris: Vec<Tri> = mesh_tris(&faces).map(|[a, b, c]| [a, c, b]).collect();
            let edge = |t: &Tri, k: usize| (t[k], t[(k + 1) % 3]);
            let edges: Vec<(Vec3, Vec3)> = tris.iter().flat_map(|t| (0..3).map(move |k| edge(t, k))).collect();
            let runs = |a: &Vec3, b: &Vec3| edges.iter().filter(|(p, q)| same_point(p, a) && same_point(q, b)).count();
            // Every edge inside is run once each way, every side of the ring once, the ring's way.
            let n = self.ring.len();
            let sides: Vec<(Vec3, Vec3)> = (0..n).map(|i| (self.ring[i].pos, self.ring[(i + 1) % n].pos)).collect();
            for (a, b) in &sides {
                assert_eq!((runs(a, b), runs(b, a)), (1, 0), "side {a:?} {b:?}");
            }
            let open = edges.iter().filter(|(a, b)| runs(b, a) == 0).count();
            assert!(open == n && edges.iter().all(|(a, b)| runs(a, b) == 1), "{open} open for {n} sides");
            // None turned away, none through another.
            assert!(tris.iter().all(|t| dot(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0])), &up) > 0.0), "turned");
            for (i, a) in tris.iter().enumerate() {
                for b in &tris[..i] {
                    let shared = a.iter().any(|p| b.iter().any(|q| same_point(p, q)));
                    let through = |a: &Tri, b: &Tri| (0..3).any(|k| edge_crossing(&a[k], &a[(k + 1) % 3], b).is_some());
                    assert!(!through(a, b) && !through(b, a) && (shared || !triangles_meet(a, b)), "{a:?} {b:?}");
                }
            }
            let f = face_faults(&faces);
            assert_eq!((f.lit_behind, f.degenerate, f.odd_edges, f.repeated), (0.0, 0.0, 0.0, 0.0));
            (tris, polys, how)
        }
    }

    /// The ring that strips of the width `w` leave at a corner in the origin, whose edges run along `edges`, counterclockwise seen from
    /// outside. Each face's new corner is where the lines beside its two edges cross; `wide` is the face with more than 180 degrees there.
    fn ring_at(edges: &[Vec3], wide: Option<usize>, w: f64, steps: &[usize]) -> Ring {
        let e: Vec<Vec3> = edges.iter().map(unit).collect();
        let n = e.len();
        let own = |j: usize| -> Own {
            let c = cross(&e[j], &e[(j + 1) % n]);
            let sine = if wide == Some(j) { -length(&c) } else { length(&c) };
            (scale(&add(&e[j], &e[(j + 1) % n]), w / sine), scale(&c, 1.0 / sine))
        };
        (0..n).fold(Ring::default(), |r, j| r.strip(e[j], own((j + n - 1) % n), own(j), steps[j]))
    }

    /// The three edges of a box's corner, from the corner into the box.
    const BOX: [Vec3; 3] = [[-1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]];
    const OUT: Vec3 = [1.0, 1.0, 1.0];

    /// The edges from the top of the pyramids of `corners20` (one_cases.rs) to their bases.
    fn pyramid(sides: usize) -> Vec<Vec3> {
        let base: &[[f64; 2]] = match sides {
            4 => &[[-2.0, -2.0], [2.0, -2.0], [2.0, 2.0], [-2.0, 2.0]],
            5 => &[[3.0, 0.0], [1.0, 3.0], [-2.0, 2.0], [-2.5, -1.5], [1.0, -2.5]],
            _ => &[[3.0, 0.0], [1.5, 2.6], [-1.5, 2.4], [-3.0, 0.2], [-1.4, -2.6], [1.6, -2.4]],
        };
        base.iter().map(|p| [p[0], p[1], -4.0]).collect()
    }

    /// The foot of an upright of `wall_on_deck`: the upright and the wall's two lower edges, the deck going round between those.
    fn foot(w: f64, steps: usize) -> Ring {
        ring_at(&[Z, Y, X], Some(1), w, &[steps; 3])
    }

    /// Two steep edges beside each other and two gentle ones.
    const TWO_STEEP: [Vec3; 4] = [[0.3, 0.0, -1.0], [0.0, 1.0, -1.0], [-1.0, 0.0, -1.0], [0.0, -0.3, -1.0]];

    /// A box's corner whose upright is open, its front and left face each ending a little beside it: two strips, and the line between.
    fn on_a_rim(steps: usize) -> Ring {
        let w = 0.3;
        let (front, left) = (unit(&[0.3, 0.0, -1.0]), unit(&[0.0, 0.3, -1.0]));
        let on_rim = |e: &Vec3, rim: &Vec3| scale(rim, w / length(&cross(e, rim)));
        let (a, b, j) = ((on_rim(&Y, &left), [-1.0, 0.0, 0.0]), (on_rim(&X, &front), [0.0, -1.0, 0.0]), ([w, w, 0.0], Z));
        Ring::default().strip(Y, j, a, steps).line(&[a]).strip(X, b, j, steps)
    }

    fn long(t: &Tri) -> f64 {
        distance(&t[0], &t[1]).max(distance(&t[1], &t[2])).max(distance(&t[2], &t[0]))
    }

    fn low(t: &Tri) -> f64 {
        length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / long(t)
    }

    fn thin(t: &Tri) -> bool {
        is_sliver(low(t), long(t))
    }

    /// Three edges of the pyramid of four, beveled 0.3 ft wide: the strips on the first and last end in one point on the plain edge.
    fn beside_plain(steps: usize) -> Ring {
        let e: Vec<Vec3> = pyramid(4).iter().map(unit).collect();
        let own = |j: usize| -> Own {
            let c = cross(&e[j], &e[(j + 1) % 4]);
            (scale(&add(&e[j], &e[(j + 1) % 4]), 0.3 / length(&c)), unit(&c))
        };
        let plain = scale(&e[3], 0.3 / length(&cross(&e[3], &e[0])));
        let (a, b) = ((plain, own(3).1), (plain, own(2).1));
        Ring::default().strip(e[0], a, own(0), steps).strip(e[1], own(0), own(1), steps).strip(e[2], own(1), b, steps)
    }

    /// The mean of a ring's normals, each for the length of the sides at it.
    fn mean_way(r: &Ring) -> Vec3 {
        let n = r.ring.len();
        unit(&(0..n).fold([0.0; 3], |s, i| add_scaled(&s, &add(&r.ring[i].normal, &r.ring[(i + 1) % n].normal), distance(&r.ring[i].pos, &r.ring[(i + 1) % n].pos))))
    }

    /// How far the highest point lies over the faces between `edges`, seen from their corner in the origin.
    fn over_faces(edges: &[Vec3], polys: &[Poly]) -> f64 {
        let normals: Vec<Vec3> = (0..edges.len()).map(|j| unit(&cross(&edges[j], &edges[(j + 1) % edges.len()]))).collect();
        polys.iter().flat_map(|p| &p.corners).flat_map(|c| normals.iter().map(|n| dot(&c.pos, n))).fold(f64::MIN, f64::max)
    }

    /// At most how many degrees the light at the new points is from the faces round them, each for its angle there, and how many two
    /// faces bend over an edge between them.
    fn light_and_bend(r: &Ring, polys: &[Poly]) -> (f64, f64) {
        let deg = |a: &Vec3, b: &Vec3| acos(dot(a, b).clamp(-1.0, 1.0)).to_degrees();
        let tris: Vec<(Tri, Vec3)> = polys.iter().map(|p| [0, 1, 2].map(|k| p.corners[k].pos)).map(|t| (t, unit(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))))).collect();
        let round = |p: &Vec3| {
            let part = |(t, n): &(Tri, Vec3)| {
                let k = (0..3).find(|k| same_point(&t[*k], p))?;
                Some(scale(n, acos(dot(&unit(&sub(&t[(k + 1) % 3], p)), &unit(&sub(&t[(k + 2) % 3], p))).clamp(-1.0, 1.0))))
            };
            unit(&tris.iter().filter_map(part).fold([0.0; 3], |s, n| add(&s, &n)))
        };
        let light = inside(r, polys).map(|c| deg(&c.normal, &round(&c.pos))).fold(0.0, f64::max);
        let beside = |a: &Tri, b: &Tri| a.iter().filter(|p| b.iter().any(|q| same_point(p, q))).count() == 2;
        let bend = (0..tris.len()).flat_map(|i| (0..i).map(move |j| (i, j))).filter(|(i, j)| beside(&tris[*i].0, &tris[*j].0)).map(|(i, j)| deg(&tris[i].1, &tris[j].1));
        (light, bend.fold(0.0, f64::max))
    }

    /// How many corners of triangles at the ring stand more than 80 degrees off the strip there. All others have the strip's light, and
    /// these one 80 degrees off their triangle.
    fn steep_on(r: &Ring, polys: &[Poly]) -> usize {
        let mut steep = 0;
        for p in polys {
            let [a, b, c] = [0, 1, 2].map(|k| p.corners[k].pos);
            let n = unit(&cross(&sub(&b, &a), &sub(&c, &a)));
            for c in &p.corners {
                let Some(on) = r.ring.iter().find(|x| same_point(&x.pos, &c.pos)) else { continue };
                let least = cos(80.0_f64.to_radians());
                if dot(&n, &on.normal) >= least {
                    assert!(distance(&c.normal, &on.normal) < 1e-9, "{:?}", c.pos);
                } else {
                    assert!((dot(&n, &c.normal) - least).abs() < 1e-9 && dot(&c.normal, &on.normal) > dot(&n, &on.normal), "{:?}", c.pos);
                    steep += 1;
                }
            }
        }
        steep
    }

    /// The corners that aren't the ring's.
    fn inside<'a>(r: &'a Ring, polys: &'a [Poly]) -> impl Iterator<Item = &'a Corner> {
        polys.iter().flat_map(|p| &p.corners).filter(|c| r.ring.iter().all(|x| !same_point(&x.pos, &c.pos)))
    }

    #[test]
    fn a_boxs_corner_is_a_piece_of_a_ball() {
        // From outside, and from inside, where the three edges turn inwards: a hollow ball.
        for (sign, up) in [(-1.0, OUT), (1.0, OUT)] {
            let edges = if sign < 0.0 { BOX } else { [X, Y, Z] };
            let middle = scale(&OUT, 0.5 * sign);
            for steps in 2..=9 {
                let r = ring_at(&edges, None, 0.5, &[steps; 3]);
                let (tris, polys, how) = r.closed(up, true);
                assert_eq!((how, tris.len()), (Closed::Round, steps * steps));
                for c in polys.iter().flat_map(|p| &p.corners) {
                    assert!((distance(&c.pos, &middle) - 0.5).abs() < 1e-6, "{:?}", c.pos);
                    assert!(distance(&c.normal, &scale(&sub(&c.pos, &middle), -2.0 * sign)) < 1e-6, "{:?}", c.normal);
                }
                assert!(!tris.iter().any(thin));
            }
        }
    }

    #[test]
    fn four_edges_five_and_six_are_rounded() {
        for sides in [4, 5, 6] {
            for steps in 1..=6 {
                let r = ring_at(&pyramid(sides), None, 0.3, &vec![steps; sides]);
                let (tris, polys, how) = r.closed(Z, true);
                assert!(how != Closed::Flat && !tris.iter().any(thin), "{sides} edges, {steps} steps: {how:?}");
                // No new point under the plane through the ring's lowest three.
                let mut by_height: Vec<Vec3> = r.ring.iter().map(|c| c.pos).collect();
                by_height.sort_by(|a, b| a[2].total_cmp(&b[2]));
                let n = unit(&cross(&sub(&by_height[1], &by_height[0]), &sub(&by_height[2], &by_height[0])));
                let n = if n[2] < 0.0 { scale(&n, -1.0) } else { n };
                assert!(inside(&r, &polys).all(|c| dot(&sub(&c.pos, &by_height[0]), &n) > 0.0), "{sides} edges, {steps} steps");
                assert!(inside(&r, &polys).count() > 0);
            }
        }
        // Strips in unlike numbers of segments, as where one is narrower.
        let r = ring_at(&pyramid(5), None, 0.3, &[2, 5, 4, 3, 1]);
        let (tris, _, how) = r.closed(Z, true);
        assert!(how == Closed::Round && !tris.iter().any(thin));
    }

    #[test]
    fn a_patch_leaves_the_strips_the_way_they_run() {
        // The triangles on the ring lie within half a segment's turn, and a little, of the strips there: 18 degrees a segment.
        for r in [ring_at(&BOX, None, 0.5, &[5; 3]), ring_at(&[BOX[0], BOX[1], [0.6, 0.2, -1.0]], None, 0.4, &[5; 3])] {
            let (tris, ..) = r.closed(OUT, true);
            for t in &tris {
                let n = unit(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0])));
                for c in r.ring.iter().filter(|c| t.iter().any(|p| same_point(p, &c.pos))) {
                    assert!(dot(&n, &c.normal) > cos(16.0_f64.to_radians()), "{:?}", c.pos);
                }
            }
        }
    }

    #[test]
    fn the_foot_of_a_wall_is_closed() {
        for steps in 1..=6 {
            let r = foot(0.2, steps);
            let (tris, _, how) = r.closed([-1.0, -1.0, 1.0], true);
            assert_eq!(how, if steps == 1 { Closed::Flat } else { Closed::Round }, "{steps}");
            assert!(!tris.iter().any(thin));
        }
        // The other way about: an inner upright that comes up to a top face.
        let (.., how) = ring_at(&[Y, X, [0.0, 0.0, -1.0]], Some(0), 0.3, &[5; 3]).closed(OUT, true);
        assert_eq!(how, Closed::Round);
    }

    #[test]
    fn a_fine_bevels_corner_is_rounded_too() {
        // 4 to 76 mm wide, in at most 5 or 12 segments, or in as many as leave none under SNAP_FT.
        for most in [5, 12] {
            for w in std::iter::successors(Some(0.0131), |w| Some(w * 1.15)).take_while(|w| *w < 0.25) {
                let steps = (2..=most).rev().find(|n| 2.0 * w * sin(45.0_f64.to_radians() / *n as f64) >= SNAP_FT).unwrap();
                for (r, up) in [(ring_at(&BOX, None, w, &[steps; 3]), OUT), (foot(w, steps), [-1.0, -1.0, 1.0])] {
                    let (tris, _, how) = r.closed(up, true);
                    assert!(how == Closed::Round && !tris.iter().any(thin), "{w} ft wide in {steps} segments: {how:?}");
                }
            }
        }
    }

    #[test]
    fn a_patch_is_lit_as_it_lies_and_has_no_creases() {
        let upright = |steps: usize| ring_at(&[Y, X, [0.0, 0.0, -1.0]], Some(0), 0.3, &[steps; 3]);
        for steps in [5, 10, 12] {
            let gentle = ring_at(&TWO_STEEP, None, 0.3, &[steps; 4]);
            let across = mean_way(&gentle);
            for (r, up, bends) in [(foot(0.3, steps), [-1.0, -1.0, 1.0], 30.0), (upright(steps), OUT, 30.0), (beside_plain(steps), Z, 55.0), (gentle, across, 55.0)] {
                let (_, polys, _) = r.closed(up, true);
                let (light, bend) = light_and_bend(&r, &polys);
                assert!(light < 1e-3 && bend < bends, "{steps} segments: light {light} degrees off, faces bend {bend}");
            }
        }
    }

    #[test]
    fn a_patch_of_rings_keeps_the_light_that_comes_in_from_the_strips() {
        for (steps, unlike) in [(5, [2, 5, 4, 3, 1]), (12, [5, 12, 9, 7, 2])] {
            let six = ring_at(&pyramid(6), None, 0.3, &[steps; 6]);
            for (r, up) in [(six, Z), (ring_at(&pyramid(5), None, 0.3, &unlike), Z), (on_a_rim(steps), [-1.0, -1.0, 1.0])] {
                let (_, polys, how) = r.closed(up, true);
                assert_eq!(how, Closed::Round);
                let outline = Outline::of(&r.ring, &r.lead);
                let own = Surface::of(&outline, &unit(&up), "test").rounded(&outline.sides()).unwrap().points;
                for c in inside(&r, &polys) {
                    let made = own.iter().find(|p| same_point(&p.pos, &c.pos)).unwrap();
                    assert!((length(&made.normal) - 1.0).abs() < 1e-9 && distance(&made.normal, &c.normal) < 1e-9, "{steps} segments: {:?}", c.pos);
                }
                let (light, _) = light_and_bend(&r, &polys);
                assert!(light < 10.0, "{steps} segments: light {light} degrees off");
            }
        }
    }

    #[test]
    fn one_steep_triangle_leaves_the_others_the_strips_light() {
        // The tip of a fin of 20 degrees, whose edge bends by 160.
        let half = 10.0_f64.to_radians();
        let r = ring_at(&[[cos(half), -sin(half), 0.0], [cos(half), sin(half), 0.0], [0.0, 0.0, -1.0]], None, 0.2, &[8; 3]);
        let (_, polys, _) = r.closed(mean_way(&r), true);
        assert!(steep_on(&r, &polys) > 0);
    }

    #[test]
    fn an_outer_corner_only_takes_away() {
        // The arcs from the steep side come near the other faces.
        for steps in [3, 5, 12] {
            let r = ring_at(&TWO_STEEP, None, 0.3, &[steps; 4]);
            let (_, polys, _) = r.closed(mean_way(&r), true);
            let over = over_faces(&TWO_STEEP, &polys);
            assert!(over < 1e-9, "{steps} segments: {over} ft over a face");
        }
    }

    #[test]
    fn a_ring_4_mm_across_is_closed_flat() {
        for steps in 2..=5 {
            // The quarter arcs of a ball whose three corners are 4 mm from each other.
            let r = ring_at(&BOX, None, 0.004 / 0.3048 / 2.0_f64.sqrt(), &[steps; 3]);
            let (tris, _, how) = r.closed(OUT, true);
            assert_eq!((how, tris.len()), (Closed::Flat, 3 * steps - 2));
        }
    }

    #[test]
    fn a_chamfers_corner_is_as_few_flat_faces_as_it_takes() {
        let flat = |r: &Ring, up: Vec3| {
            let (tris, polys, how) = r.closed(up, false);
            assert_eq!(how, Closed::Flat);
            // Lit flat.
            for p in &polys {
                let n = unit(&cross(&sub(&p.corners[1].pos, &p.corners[0].pos), &sub(&p.corners[2].pos, &p.corners[0].pos)));
                assert!(p.corners.iter().all(|c| distance(&c.normal, &n) < 1e-9));
            }
            (tris.len(), polys.len())
        };
        assert_eq!(flat(&ring_at(&BOX, None, 0.5, &[1; 3]), OUT), (1, 1));
        assert_eq!(flat(&ring_at(&pyramid(4), None, 0.3, &[1; 4]), Z), (2, 1));
        assert_eq!(flat(&ring_at(&pyramid(5), None, 0.3, &[1; 5]), Z), (3, 3));
        assert_eq!(flat(&foot(0.2, 1), [-1.0, -1.0, 1.0]), (1, 1));
    }

    #[test]
    fn two_points_close_together_stay_on_the_ring_and_are_one_inside() {
        // A point 0.004 ft past a side's second one, on the same arc.
        let mut r = ring_at(&BOX, None, 0.5, &[5; 3]);
        let (c, turn) = (r.ring[1].clone(), 0.008_f64);
        let along = unit(&cross(&r.lead[1].unwrap(), &c.normal));
        let along = if dot(&along, &sub(&r.ring[2].pos, &c.pos)) > 0.0 { along } else { scale(&along, -1.0) };
        let normal = add(&scale(&c.normal, cos(turn)), &scale(&along, sin(turn)));
        r.ring.insert(2, Corner { pos: add_scaled(&c.pos, &sub(&normal, &c.normal), 0.5), normal, ..c });
        r.lead.insert(2, r.lead[1]);
        let (tris, _, how) = r.closed(OUT, true);
        assert_eq!((how, tris.len(), tris.iter().filter(|t| thin(t)).count()), (Closed::Round, 26, 1));
    }

    #[test]
    fn a_strip_that_ends_alone_gets_a_flat_end() {
        // One edge of the pyramid of four, cut square to it 0.6 ft from the top: the strip's end, and the cut's line over the others.
        let e: Vec<Vec3> = pyramid(4).iter().map(unit).collect();
        let n: Vec<Vec3> = (0..4).map(|j| unit(&cross(&e[j], &e[(j + 1) % 4]))).collect();
        let from = add_scaled(&scale(&e[0], 0.6), &unit(&cross(&e[0], &n[3])), 0.3);
        let to = add_scaled(&scale(&e[0], 0.6), &unit(&cross(&n[0], &e[0])), 0.3);
        let cut = |k: usize| (scale(&e[k], 0.6 / dot(&e[k], &e[0])), n[k]);
        let r = Ring::default().strip(e[0], (from, n[3]), (to, n[0]), 5).line(&[(to, n[0]), cut(1), cut(2), cut(3)]);
        let up = scale(&e[0], -1.0);
        let (_, polys, how) = r.closed(up, true);
        assert_eq!((how, polys.len()), (Closed::Flat, 1));
        assert!(polys[0].corners.iter().all(|c| distance(&c.normal, &up) < 1e-9));
    }

    #[test]
    fn a_corner_on_a_rim_is_rounded_up_to_it() {
        let (tris, _, how) = on_a_rim(5).closed([-1.0, -1.0, 1.0], true);
        assert!(how == Closed::Round && !tris.iter().any(thin), "{how:?}");
    }

    #[test]
    fn a_plain_edge_among_beveled_ones_is_met() {
        let r = beside_plain(5);
        let (tris, _, how) = r.closed(Z, true);
        assert_eq!((how, tris.len()), (Closed::Round, 25));
    }

    #[test]
    fn a_corner_keeps_its_picture_and_its_trailer() {
        let r = ring_at(&pyramid(6), None, 0.3, &[4; 6]);
        let (_, polys, _) = r.closed(Z, true);
        // On the ring the ring's own; inside, places between the ring's.
        for c in polys.iter().flat_map(|p| &p.corners) {
            match r.ring.iter().find(|x| same_point(&x.pos, &c.pos)) {
                Some(x) => assert_eq!((x.uv, x.normal), (c.uv, c.normal)),
                None => (0..2).for_each(|k| {
                    let of = |f: fn(f64, f64) -> f64, from: f64| r.ring.iter().fold(from, |m, x| f(m, x.uv[k]));
                    assert!(c.uv[k] > of(f64::min, 1e9) && c.uv[k] < of(f64::max, -1e9));
                }),
            }
        }
    }

    #[test]
    fn a_ring_that_crosses_itself_or_runs_the_other_way_is_refused() {
        let folded = |r: Result<(Vec<Poly>, Closed), Stop>| matches!(r, Err(Stop::Caught(c)) if matches!(*c, Caught::Thin(ref t) if t.fold));
        // The foot of a blade of 40 degrees: the strips on its two sides run through each other before they meet.
        let blade = ring_at(&[Z, [cos(0.7), sin(0.7), 0.0], X], Some(1), 0.2, &[5; 3]);
        assert!(folded(blade.close([-1.0, -0.36, 0.8], true)));
        let mut back = ring_at(&BOX, None, 0.5, &[5; 3]);
        back.ring.reverse();
        assert!(folded(back.close(OUT, true)));
        assert!(folded(back.close(OUT, false)));
        // Two points make no face.
        assert!(close(&back.ring[..2], &back.lead[..2], &OUT, true, &[7], "test").is_err());
    }

    #[test]
    fn corners_of_every_kind_are_closed() {
        // Three to seven edges at any height all round, some turning inwards. A strip has a step for every 20 degrees of its bend, or as
        // many as leave none under SNAP_FT.
        let mut seed = 12345_u32;
        let mut any = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from(seed) / 4_294_967_296.0
        };
        let (mut made, mut seams, mut over) = ([0; 3], [0; 2], f64::MIN);
        while made.iter().sum::<usize>() < 300 {
            let n = 3 + (any() * 5.0) as usize;
            let mut round: Vec<f64> = (0..n).map(|_| any() * 360.0).collect();
            round.sort_by(f64::total_cmp);
            let level = any() * 80.0 - 80.0;
            let edges: Vec<Vec3> = round
                .iter()
                .map(|a| {
                    let (a, up) = (a.to_radians(), (level + (any() - 0.5) * 50.0).to_radians());
                    [cos(a) * cos(up), sin(a) * cos(up), sin(up)]
                })
                .collect();
            let w = 0.02 + any() * 0.4;
            let next = |j: usize| (j + 1) % n;
            let faces_ok = (0..n).all(|j| {
                let (c, gap) = (dot(&edges[j], &edges[next(j)]), (round[next(j)] - round[j] + 360.0) % 360.0);
                c < cos(15.0_f64.to_radians()) && c > cos(160.0_f64.to_radians()) && gap < 171.0
            });
            if !faces_ok {
                continue;
            }
            let normals: Vec<Vec3> = (0..n).map(|j| unit(&cross(&edges[j], &edges[next(j)]))).collect();
            let bends: Vec<f64> = (0..n).map(|j| acos(dot(&normals[(j + n - 1) % n], &normals[j])).to_degrees()).collect();
            if bends.iter().any(|b| *b < 5.0) {
                continue;
            }
            let steps = |bend: &f64| {
                let long = w / (bend / 2.0).to_radians().tan() * bend.to_radians();
                ((bend / 20.0).ceil() as usize).min((long / SNAP_FT) as usize).max(1)
            };
            let r = ring_at(&edges, None, w, &bends.iter().map(steps).collect::<Vec<usize>>());
            let up = mean_way(&r);
            // Strips that run through each other leave no outline to close.
            if !Outline::of(&r.ring, &r.lead).is_plain(&up) {
                continue;
            }
            let (tris, polys, how) = r.closed(up, true);
            // A thin triangle only where the ring has a side as short, or where it had to be closed flat; and then none like a hair.
            let short = |t: &Tri| (0..r.ring.len()).any(|i| {
                let (a, b) = (&r.ring[i].pos, &r.ring[(i + 1) % r.ring.len()].pos);
                distance(a, b) < SNAP_FT && [a, b].iter().all(|p| t.iter().any(|q| same_point(p, q)))
            });
            assert!(tris.iter().all(|t| if how == Closed::Flat { low(t) >= SNAP_FT / 10.0 } else { !thin(t) || short(t) }), "{how:?}");
            made[how as usize] += 1;
            steep_on(&r, &polys);
            // A seam: a triangle that stands more than 80 degrees off a strip it touches, whatever lights it. Told apart for corners with
            // an edge that bends more than 100 degrees.
            let steep = |t: &Tri| {
                let n = unit(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0])));
                r.ring.iter().any(|c| t.iter().any(|p| same_point(p, &c.pos)) && dot(&n, &c.normal) < cos(80.0_f64.to_radians()))
            };
            seams[usize::from(bends.iter().any(|b| *b > 100.0))] += usize::from(tris.iter().any(steep));
            if (0..n).all(|j| dot(&cross(&normals[(j + n - 1) % n], &normals[j]), &edges[j]) < 0.0) {
                over = over.max(over_faces(&edges, &polys));
            }
        }
        // Most of them rounded, though many bend this way and that; a seam only at sharp ones; and nothing over an outer corner's faces.
        assert!(made[0] > 200 && made[1] > 0 && made[2] > 0, "{made:?}");
        assert!(seams[0] == 0 && seams[1] < 75 && over < 1e-9, "seams {seams:?}, {over} ft over a face");
    }
}
