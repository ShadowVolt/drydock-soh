// SPDX-License-Identifier: MIT
//! The strips of a bevel, which fill the band that was taken out along its edges. A strip goes from section to section. Each is an
//! arc, for a chamfer a line, from its point on the line left of the edge to its point on the line right of it. The strip has every
//! corner of both lines, so it closes with the surface beside it. On the way it may change its width and its number of segments, and
//! where a section is one point it runs out in it.
//!
//! Links that go on in each other, as round a rim or where a cut has left an edge in pieces, have one strip together (`Run`). A section
//! over which the strip runs straight on and shows the same makes no corners.
//!
//! **A line's place can lie on another face** than the one beside its edge, past a plain edge. What the section goes by is the way from
//! there to the edge then, not the way that face runs, or it would stand over the edge (`Bend`). At a corner such a place can lie far
//! off the strip's own round. There the section still passes the edge as closely as that round does; and the strip has one of its own
//! again as soon as both its lines run beside the edge (`waists`): else it would lean from one end to the other. That one has places
//! inside the strip only, none on its lines.
//!
//! **Light.** Inside, a strip is lit by its own surface, on its two lines by the faces there, so that the light runs on. At a section the
//! light of both stretches is averaged, but where a sharp edge turns by more than SMOOTH_CREASE_DEG. Where a strip runs out its segments
//! come together in one corner a little before the point: in the point itself each would have a light of its own. A chamfer is lit flat.
//! Where the faces were lit as one smooth surface over the edge, a round strip has that light, not its own (`light_before`): the hull was to look
//! smooth there, and would get a ripple along every edge.
//!
//! **Paint and picture.** A strip shows what the face on one side of it shows, all the way along: the side with the lowest triangle.
//! Its picture is that face's, carried on over the round as if this were laid flat, at the size it has there, and where the face changes
//! its look, so does the strip. The seam lies on the other side; there is none where one picture lies flat over both faces.
//! Nothing here is ported from the game. Units are feet.

use crate::build::hull::arc::{arc_section, arc_tangents, section_by_handles};
use crate::build::hull::bevel::common::{BevelOptionsResult, DEG, thin_at};
use crate::build::hull::bevel::one::corners::{as_one, square, thinness};
use crate::build::hull::bevel::one::graph::{GENTLE_DEG, Graph, NodeKind};
use crate::build::hull::bevel::one::lines::{Section, Trimmed};
use crate::build::hull::fillet::tile;
use crate::build::hull::fold::{FACE_FLAT_FT, fitted_plane};
use crate::build::hull::kernel::{Corner, HullMesh, Poly, SNAP_FT, lerp_corner};
use crate::build::hull::recut::same_picture;
use crate::build::hull::refusal::Stop;
use crate::build::shapes::MIN_EDGE_FT;
use crate::geometry::normals::SMOOTH_CREASE_DEG;
use crate::geometry::rasterise::FUZZ;
use crate::js::jsmath::{acos, atan2, cos, sin, tan};
use crate::js::jsnum::fround;
use crate::model::index::QuickMap;
use crate::vec3::{Vec2, Vec3, add, add_scaled, cross, distance, dot, length as len, lerp, mid, newell, scale, sub, unit_recip as unit, unit_recip_or_zero, unit_square_to};
use std::collections::HashMap;

/// A strip that leans further than this over its edge, by the cosine, can't end in a plane: it would run on and on.
const LEAST_ACROSS: f64 = 0.05;
/// How far apart two faces' pictures may be at the edge between them, in parts of the picture, and still be one.
const ONE_PICTURE: f64 = 1e-3;
/// Two maps go on in each other at a section when they set the strip's other side no further apart than this share of the way there.
const LIKE_MAPS: f64 = 0.25;
/// At a turn the picture is carried on the longer the sharper it is, by one over 1 and the turn's cosine. That sum counts as no less than
/// this, a turn of 120 degrees.
const LEAST_TURN: f64 = 0.5;
/// Where a strip runs out its segments come together this share of the way from the point to the middle of the section before it: the nearer
/// the shorter the one ridge from there to the point, but not so near that it leaves a sliver.
const BEFORE_POINT: [f64; 2] = [1.0 / 6.0, 1.0 / 3.0];
/// A line's place is where it would be on a flat face when it is no further than this share of the width from there.
const EXACT_SHARE: f64 = 0.01;
/// It counts as beside the edge up to the first of these shares, and as far off it from the second on.
const BESIDE_SHARE: f64 = 0.1;
const ASTRAY_SHARE: f64 = 0.3;
/// How much of a section's middle either of its places may make up, both told from the edge. An arc over a sharp edge has 0.4 of each, over
/// a gentle one 0.25; with less than 0 the curve would have a loop.
const MIDDLE_SHARES: [f64; 2] = [0.05, 0.45];
/// A strip's section after a corner stays this share of the width clear of the corner's own.
const CLEAR_SHARE: f64 = 0.25;
/// How far a section's place may lie off the straight way past it, in feet, without the section being needed.
const ASKEW_FT: f64 = SNAP_FT / 2.0;
/// The steepest that a section may set out along its edge where a plain edge comes up into its end, over the way across.
const STEEPEST: f64 = 1.5;
/// Two strips' ends with the same two corners have one section where their edges bend alike, to so many degrees.
const ALIKE_DEG: f64 = 0.5;
/// How far round, by the cosine to its own, a strip takes the light that was there: a part may be lit from behind.
pub(crate) const LEAST_LIT: f64 = 0.2;
/// A section that a strip lit as one surface runs straight over is left out where the light changes evenly over it, but for this.
const EVEN_LIGHT_DEG: f64 = 1.0;

/// What `strips` makes.
#[derive(Default)]
pub(crate) struct Strips {
    pub polys: Vec<Poly>,
    /// The sections in which strips end, by link and end (0 at `ends[0]`): not points, nor where a strip goes on in the next link's.
    /// Each has its corners in the order in which the ring round its node takes them, counterclockwise seen from outside: looking along
    /// the strip away from the node, from the line on its right to the one on its left. Their places are those of the strip's faces, bit
    /// for bit, their normals square to the edge, or near it where a face is lit so: the edge's direction is the ring's `lead`.
    pub ends: HashMap<(usize, usize), Vec<Corner>>,
    /// What the strips show at these ends. All of a ring's corners have to be in one picture, second picture and trailer included. Where
    /// every side of the ring is a strip's, all have one `attr`, and any two agree in uv and trailer at the corner where they meet, they
    /// are. Else take the look that most of the strips have (`Look::is`) and lay in it (`Look::laid`) every corner that isn't from a strip
    /// with that look. That goes for all points of sides without a strip, as at a rim or on a line over several faces: `ends` has none of
    /// them, and the faces' own corners there are in the faces' pictures. A corner that two sides share is taken from the strip that has
    /// the look, be it the last corner of that strip's end.
    pub looks: HashMap<(usize, usize), Look>,
    /// The light the strips have at the corners of these ends, where it is that of the smooth surface that was there and not their own.
    pub light: HashMap<(usize, usize), Vec<Vec3>>,
}

/// What a strip shows at an end: its faces' attributes, and a picture by which all corners of the ring there can be laid in one.
pub(crate) struct Look {
    pub attr: Vec<u8>,
    map: Map,
    round: bool,
}

impl Look {
    /// A corner of the ring as this strip's picture and trailer go on over it, which is as on a ball that touches the face at the strip's
    /// end, rolled out from there. The strip's own corners stay as they are, but for rounding, where they stand square to the edge.
    pub(crate) fn laid(&self, c: &Corner) -> Corner {
        let to = sub(&c.pos, &self.map.at.pos);
        let level = square(&to, &self.map.facing);
        let (far, wide) = (len(&to), len(&level));
        // An arc that leaves the face here and ends there turns by twice the angle between its chord and the face.
        let lean = atan2(dot(&to, &self.map.facing).abs(), wide);
        let long = if self.round && lean > 0.0 { far * lean / sin(lean) } else { far };
        let off = if wide > 0.0 { scale(&level, long / wide) } else { level };
        Corner { uv: self.map.uv(&off).map(fround), extra: self.map.trailer(&off), ..c.clone() }
    }

    /// Whether another strip shows the same paint and picture, so that its corners stay as they are in a ring that has this look.
    pub(crate) fn is(&self, o: &Look) -> bool {
        let there = self.map.clone().moved(&sub(&o.map.at.pos, &self.map.at.pos)).at;
        self.attr == o.attr && same_picture(&there, &o.map.at) && (0..2).all(|k| distance(&self.map.grow[k], &o.map.grow[k]) <= ONE_PICTURE)
    }
}

/// How a picture lies on a face at one of its corners.
#[derive(Clone)]
struct Map {
    at: Corner,
    /// The way the face looks.
    facing: Vec3,
    /// How much u and v grow over a foot of the face, each as a vector in it; and the trailer's second pair.
    grow: [Vec3; 2],
    second: [Vec3; 2],
}

impl Map {
    /// The picture's place so far from the corner on the face laid flat.
    fn uv(&self, off: &Vec3) -> Vec2 {
        [0, 1].map(|k| self.at.uv[k] + dot(off, &self.grow[k]))
    }

    /// The trailer there: the corner's, its second picture carried on like the first.
    fn trailer(&self, off: &Vec3) -> Vec<u8> {
        let mut out = self.at.extra.clone();
        if let Some(uv) = second_uv(&out) {
            for k in 0..2 {
                out[1 + 4 * k..5 + 4 * k].copy_from_slice(&((uv[k] + dot(off, &self.second[k])) as f32).to_be_bytes());
            }
        }
        out
    }

    /// The same map, told from a place so far from its corner.
    fn moved(self, off: &Vec3) -> Map {
        Map { at: Corner { pos: add(&self.at.pos, off), uv: self.uv(off), extra: self.trailer(off), normal: self.at.normal }, ..self }
    }
}

/// A trailer's second UV (format/geometry.rs), where it has one.
fn second_uv(extra: &[u8]) -> Option<Vec2> {
    let at = |k: usize| Some(f64::from(f32::from_be_bytes(extra.get(k..k + 4)?.try_into().ok()?)));
    if extra.first()? & 0x02 != 0 { Some([at(1)?, at(5)?]) } else { None }
}

/// The trimmed mesh, with the triangles round each of its corners.
struct Rest<'a> {
    m: &'a HullMesh,
    /// Where each corner's triangles begin in `round`, and, one on, where they end.
    first: Vec<u32>,
    round: Vec<u32>,
}

impl<'a> Rest<'a> {
    fn of(m: &'a HullMesh) -> Rest<'a> {
        // Counted two on, summed, and then each moved up to its end as its triangles are put in.
        let mut first = vec![0; m.pos.len() + 2];
        m.tris.iter().flat_map(|t| t.v).for_each(|v| first[v as usize + 2] += 1);
        for i in 2..first.len() {
            first[i] += first[i - 1];
        }
        let mut round = vec![0; 3 * m.tris.len()];
        for (i, t) in m.tris.iter().enumerate() {
            for v in t.v {
                let at = &mut first[v as usize + 1];
                round[*at as usize] = i as u32;
                *at += 1;
            }
        }
        Rest { m, first, round }
    }

    fn round(&self, v: u32) -> &[u32] {
        &self.round[self.first[v as usize] as usize..self.first[v as usize + 1] as usize]
    }

    fn pos(&self, v: u32) -> &Vec3 {
        &self.m.pos[v as usize]
    }

    /// The corner of triangle `t` that comes `by` after `v`.
    fn after(&self, t: u32, v: u32, by: usize) -> u32 {
        let c = &self.m.tris[t as usize].v;
        c[(c.iter().position(|x| *x == v).unwrap_or(0) + by) % 3]
    }

    fn corner(&self, t: u32, v: u32) -> &Corner {
        let t = &self.m.tris[t as usize];
        &t.c[t.v.iter().position(|x| *x == v).unwrap_or(0)]
    }

    /// The open edges that leave corner `v`, the way their triangles run: the far end of each, and its triangle.
    fn leaving(&self, v: u32) -> impl Iterator<Item = (u32, u32)> + '_ {
        let round = self.round(v);
        let open = move |w: u32| w != v && !round.iter().any(|t| self.after(*t, v, 2) == w);
        round.iter().map(move |t| (self.after(*t, v, 1), *t)).filter(move |x| open(x.0))
    }

    /// The way over open edges from one corner to another, as the triangles there run: its corners, both ends included, and the triangle
    /// at each edge. Of several open edges at a corner it takes the one that heads most for the end. None where it doesn't get there.
    fn along(&self, from: u32, to: u32) -> Option<(Vec<u32>, Vec<u32>)> {
        let (mut ids, mut tris, mut v) = (vec![from], vec![], from);
        while v != to {
            let p = self.pos(v);
            let ahead = sub(self.pos(to), p);
            let heads = |w: u32| dot(&unit_recip_or_zero(&sub(self.pos(w), p)), &ahead);
            let (w, t) = self.leaving(v).max_by(|a, b| heads(a.0).total_cmp(&heads(b.0)))?;
            if ids.len() > self.m.pos.len() {
                return None;
            }
            ids.push(w);
            tris.push(t);
            v = w;
        }
        Some((ids, tris))
    }

    /// A triangle's area, twice, along the way it faces: it is stored clockwise seen from outside.
    fn area(&self, t: u32) -> Vec3 {
        let [a, b, c] = self.m.tris[t as usize].v.map(|v| self.pos(v));
        cross(&sub(c, a), &sub(b, a))
    }

    /// How low a triangle is, over its longest side.
    fn low(&self, t: u32) -> f64 {
        let [a, b, c] = self.m.tris[t as usize].v.map(|v| self.pos(v));
        let longest = distance(a, b).max(distance(b, c)).max(distance(c, a));
        if longest > 0.0 { len(&self.area(t)) / longest } else { 0.0 }
    }

    /// How the picture lies at corner `v` of triangle `t`. It is read from the highest of the triangles there that go on from this one: a
    /// needle's own numbers say little.
    fn map(&self, v: u32, t: u32) -> Map {
        let (own, attr, facing) = (self.corner(t, v), &self.m.tris[t as usize].attr, unit_recip_or_zero(&self.area(t)));
        let like = |i: &u32| {
            let faces = dot(&unit_recip_or_zero(&self.area(*i)), &facing) >= cos(GENTLE_DEG * DEG);
            (faces || facing == [0.0; 3]) && self.m.tris[*i as usize].attr == *attr && same_picture(self.corner(*i, v), own)
        };
        let best = self.round(v).iter().copied().filter(like).max_by(|i, j| self.low(*i).total_cmp(&self.low(*j))).unwrap_or(t);
        let tri = &self.m.tris[best as usize];
        let [a, b, c] = tri.v.map(|v| self.pos(v));
        let (ab, ac) = (sub(b, a), sub(c, a));
        let n = cross(&ab, &ac);
        // How the shares of b and c grow over the triangle.
        let shares = if self.low(best) > FUZZ { [cross(&ac, &n), cross(&n, &ab)].map(|x| scale(&x, 1.0 / dot(&n, &n))) } else { [[0.0; 3]; 2] };
        let grow = |of: [f64; 3]| add(&scale(&shares[0], of[1] - of[0]), &scale(&shares[1], of[2] - of[0]));
        let second = tri.c.each_ref().map(|c| second_uv(&c.extra).unwrap_or([0.0; 2]));
        Map {
            at: Corner { pos: *self.pos(v), ..own.clone() },
            facing: unit_recip_or_zero(&self.area(best)),
            grow: [0, 1].map(|k| grow(tri.c.each_ref().map(|c| c.uv[k]))),
            second: [0, 1].map(|k| grow(second.map(|uv| uv[k]))),
        }
    }

    /// Whether two triangles at corner `v` show the same there.
    fn alike(&self, v: u32, t: u32, u: u32) -> bool {
        self.m.tris[t as usize].attr == self.m.tris[u as usize].attr && same_picture(self.corner(t, v), self.corner(u, v))
    }

    /// The face's light at corner `v` of triangle `t`, or `own`, the strip's, where they are further apart than `deg`.
    fn light(&self, t: u32, v: u32, own: &Vec3, deg: f64) -> Vec3 {
        let n = unit_recip_or_zero(&self.corner(t, v).normal);
        if dot(&n, own) >= cos(deg * DEG) { n } else { *own }
    }
}

/// A section of a run. The first of two is the left one's, looking along the run.
struct Cut {
    ids: [u32; 2],
    /// As the link before it has them, and as the one after.
    dirs: [[Vec3; 2]; 2],
    ft: f64,
    segments: usize,
}

impl Cut {
    /// Whether the strip runs out here.
    fn is_point(&self) -> bool {
        self.ids[0] == self.ids[1]
    }
}

/// Stretches of strips that go on in each other: their sections, and between each two the link they lie on, with whether that runs the
/// other way. `ends` has the link and end at which it begins and ends, None for one that leads back to its beginning: there a last link
/// goes from the last section to the first.
struct Run {
    cuts: Vec<Cut>,
    links: Vec<(usize, bool)>,
    ends: Option<[(usize, usize); 2]>,
}

/// The edge as a section has it: a place on it, the ways from it into the faces on the left and right, square to it, and the strip's
/// width.
struct Bend {
    on: Vec3,
    into: [Vec3; 2],
    ft: f64,
}

impl Bend {
    /// The handles of a section's curve between two places, square to the edge along `way`, and whether it is askew: a place lies further
    /// off than beside the edge. None where the faces run straight from the edge to both, as `dirs` say: then the curve is the arc of
    /// these. Else it leaves each place toward the edge, as an arc would over the edge between the ways to both. The further off they lie,
    /// the more its middle is that of the strip's own arc instead.
    fn handles(&self, p: [&Vec3; 2], dirs: &[Vec3; 2], way: &Vec3) -> Option<([Vec3; 2], bool)> {
        let to = p.map(|p| square(&sub(p, &self.on), way));
        let ways = to.each_ref().map(unit_recip_or_zero);
        let astray = (0..2).map(|k| distance(&to[k], &scale(&self.into[k], self.ft)) / self.ft).fold(0.0, f64::max);
        if astray <= EXACT_SHARE && (0..2).all(|k| len(&add(&ways[k], &dirs[k])) <= EXACT_SHARE) {
            return None;
        }
        let turn = |[a, b]: &[Vec3; 2]| acos((-dot(a, b)).clamp(-1.0, 1.0));
        let own = turn(&ways);
        let even = if own > 1e-3 { tan(own / 4.0) / (2.0 * sin(own / 2.0)) } else { 0.25 };
        let middle = scale(&unit_recip_or_zero(&add(&self.into[0], &self.into[1])), self.ft * tan(turn(&self.into) / 4.0));
        let strips = shares(&middle, &to).unwrap_or([even; 2]);
        let far = ((astray - BESIDE_SHARE) / (ASTRAY_SHARE - BESIDE_SHARE)).clamp(0.0, 1.0);
        // A cubic's middle has an eighth of each place and three of each handle's end.
        let handle = |k: usize| 1.0 - (even + far * (strips[k].clamp(MIDDLE_SHARES[0], MIDDLE_SHARES[1]) - even) - 0.125) * 8.0 / 3.0;
        Some(([0, 1].map(|k| scale(&to[k], -handle(k))), astray > BESIDE_SHARE))
    }
}

/// How much of `a` and `b` together make up `v`, as nearly as they can; None where they run alike.
fn shares(v: &Vec3, [a, b]: &[Vec3; 2]) -> Option<[f64; 2]> {
    let (aa, ab, bb) = (dot(a, a), dot(a, b), dot(b, b));
    let (va, vb) = (dot(v, a), dot(v, b));
    let all = aa * bb - ab * ab;
    (all > 1e-4 * aa * bb).then(|| [(va * bb - vb * ab) / all, (vb * aa - va * ab) / all])
}

/// What lies between two sections next to each other.
struct Bay {
    link: usize,
    /// The edge's direction, along the run.
    way: Vec3,
    /// The corners of the left line and the right one, along the run, and the triangle beside it from each to the next.
    lines: [Vec<u32>; 2],
    beside: [Vec<u32>; 2],
    /// The triangle whose look the strip has here.
    look: u32,
    /// Whether the face it is of looks the same all along.
    whole: bool,
}

/// How the places of a strip's last section stand along its edge.
enum Stand {
    /// Evenly from the one on the left line to the one on the right, but held back from the strips next to it at `node`: `out` is 1 where the
    /// run leaves the node, -1 where it comes to it, and `beside` has the directions in which the ones on its left and right leave it.
    /// `crests`: where a plain edge comes up into the place on the left line, or the right one, the way it would go on, and how sharp it is
    /// from 0 to 1. The section sets out that way, else the plain edge would end in a tip that stands over all that follows.
    Even { node: Vec3, out: f64, beside: [Vec3; 2], crests: [Option<(Vec3, f64)>; 2] },
    /// In the plane of this normal.
    Plane(Vec3),
}

/// What one stretch has of a section at its end: the directions into the strip, square to its edge, and for each place the way the
/// section runs there, how far it has gone from the left line, and how far the place lies along the edge from the first.
struct Seen {
    /// It is unlike the strip's own section, as one of its places doesn't lie beside the edge, or beside that of the strip it joins there,
    /// or as that strip's own is another.
    askew: bool,
    dirs: [Vec3; 2],
    runs: Vec<Vec3>,
    gone: Vec<f64>,
    along: Vec<f64>,
}

/// A section's places, and what they carry in the stretch before it and in the one after.
struct Made {
    at: Vec<Vec3>,
    /// Which part of the way across each place is.
    share: Vec<f64>,
    seen: [Option<Seen>; 2],
    /// The strip's own normals, and those it is lit by.
    own: [Vec<Vec3>; 2],
    lit: [Vec<Vec3>; 2],
    /// It has the light that the faces had, or some of it.
    as_before: [bool; 2],
    corners: [Vec<Corner>; 2],
    maps: [Option<Map>; 2],
    /// One picture lies flat over both faces.
    one_picture: [bool; 2],
    /// Whether paint and picture go on over it.
    goes_on: bool,
}

impl Made {
    /// The place that part of the way across.
    fn place(&self, share: f64) -> Vec3 {
        if self.at.len() < 2 {
            return self.at[0];
        }
        let k = self.share.partition_point(|s| *s < share).clamp(1, self.at.len() - 1);
        lerp(&self.at[k - 1], &self.at[k], (share - self.share[k - 1]) / (self.share[k] - self.share[k - 1]))
    }

    /// The corners it has in the stretch before it (0) or after (1). A point has one for each of the strip's segments there, `to` being the
    /// corners of the section at the other end: lit as the strip is in the middle of that segment.
    fn row(&self, x: usize, to: &[Corner]) -> Vec<[Corner; 2]> {
        match &self.corners[x][..] {
            [c] => to.windows(2).map(|w| unit(&add(&w[0].normal, &w[1].normal))).map(|normal| [(); 2].map(|_| Corner { normal, ..c.clone() })).collect(),
            l => l.windows(2).map(|w| [w[0].clone(), w[1].clone()]).collect(),
        }
    }
}

/// A section of the strip's own between two others, with places inside the strip only: its first and last lie on the lines, which have no
/// corner there.
struct Waist {
    at: Vec<Vec3>,
    seen: Seen,
    /// The faces' light where it meets the lines.
    faces: [Vec3; 2],
    corners: Vec<Corner>,
}

/// The plane through both ends of a section that stands as nearly square to `way` as it can: its normal.
fn squarest(p: [&Vec3; 2], way: &Vec3) -> Vec3 {
    let across = sub(p[1], p[0]);
    unit_recip_or_zero(&add_scaled(way, &across, -dot(way, &across) / dot(&across, &across)))
}

/// Fills the bands of a trimmed mesh. A refusal names a place whose lines lead nowhere: the mesh and its sections don't belong together.
/// `m` is the mesh before the cut, the one the graph is of.
pub(crate) fn strips(m: &HullMesh, t: &Trimmed, g: &Graph, o: &BevelOptionsResult, what: &str) -> Result<Strips, Stop> {
    let work = Work { m, t, g, rest: Rest::of(&t.mesh), closed: closings(t), round: o.round, what };
    let mut out = Strips::default();
    for run in work.runs() {
        work.build(&run, &mut out)?;
    }
    Ok(out)
}

/// Where a strip ends at an outline: the node, and the ends of the strips that come to its left and its right there, as its link has
/// them; None where it ends alone.
struct Closing {
    node: usize,
    beside: Option<[(usize, usize); 2]>,
}

/// The section with which a link's strip begins or ends.
fn section_at(t: &Trimmed, (link, end): (usize, usize)) -> Option<&Section> {
    let l = &t.strips[link];
    if end == 0 { l.first()?.first() } else { l.last()?.last() }
}

fn closings(t: &Trimmed) -> HashMap<(usize, usize), Closing> {
    let mut out = HashMap::new();
    for (node, sides) in &t.outlines {
        let here: Vec<(u32, (usize, usize))> = sides.iter().filter_map(|s| Some((s.id, s.strip?))).collect();
        for (j, (id, at)) in here.iter().enumerate() {
            let [before, after] = [j + here.len() - 1, j + 1].map(|k| here[k % here.len()].1);
            let left_first = section_at(t, *at).is_some_and(|s| s.ids[0] == *id);
            let beside = if left_first { [before, after] } else { [after, before] };
            out.insert(*at, Closing { node: *node, beside: (here.len() > 1).then_some(beside) });
        }
    }
    out
}

struct Work<'a> {
    m: &'a HullMesh,
    t: &'a Trimmed,
    g: &'a Graph,
    rest: Rest<'a>,
    closed: HashMap<(usize, usize), Closing>,
    round: bool,
    what: &'a str,
}

impl Work<'_> {
    /// The stretches of all links, those that share a section put together.
    fn runs(&self) -> Vec<Run> {
        let is_point = |s: &Section| s.ids[0] == s.ids[1];
        debug_assert!(self.t.strips.iter().flatten().all(|s| s.len() > 1), "a stretch without a second section leaves its band open");
        let all: Vec<(usize, &[Section])> = self.t.strips.iter().enumerate().flat_map(|(l, s)| s.iter().map(move |s| (l, &s[..]))).filter(|(_, s)| s.len() > 1 && !s.iter().all(is_point)).collect();
        // The ends at each section that is no point: of these there are two where a strip goes on in another's.
        let last = |i: usize, end: usize| &all[i].1[end * (all[i].1.len() - 1)];
        let key = |s: &Section| u64::from(s.ids[0].min(s.ids[1])) << 32 | u64::from(s.ids[0].max(s.ids[1]));
        let mut at: QuickMap<u64, Vec<[usize; 2]>> = QuickMap::default();
        let ends = || (0..all.len()).flat_map(|i| [[i, 0], [i, 1]]);
        ends().filter(|[i, end]| !is_point(last(*i, *end))).for_each(|e| at.entry(key(last(e[0], e[1]))).or_default().push(e));
        let next = |e: [usize; 2]| match at.get(&key(last(e[0], e[1]))).map(|l| &l[..]) {
            Some([a, b]) => Some(if *a == e { *b } else { *a }),
            _ => None,
        };
        let mut done = vec![false; all.len()];
        let mut out = vec![];
        // First from every end that leads nowhere on; what is left then leads back to itself.
        for start in ends().filter(|e| next(*e).is_none()).chain(ends()) {
            if done[start[0]] {
                continue;
            }
            let mut run = Run { cuts: vec![], links: vec![], ends: None };
            let mut here = start;
            loop {
                let ([i, from], (link, sections)) = (here, all[here[0]]);
                done[i] = true;
                for k in 0..sections.len() {
                    let s = &sections[if from == 0 { k } else { sections.len() - 1 - k }];
                    let turned = |x: [Vec3; 2]| if from == 0 { x } else { [x[1], x[0]] };
                    match run.cuts.last_mut().filter(|_| k == 0) {
                        Some(c) => c.dirs[1] = turned(s.dirs),
                        None => run.cuts.push(Cut { ids: if from == 0 { s.ids } else { [s.ids[1], s.ids[0]] }, dirs: [turned(s.dirs); 2], ft: s.ft, segments: s.segments.max(1) as usize }),
                    }
                    if k > 0 {
                        run.links.push((link, from == 1));
                    }
                }
                match next([i, 1 - from]) {
                    Some(e) if !done[e[0]] => here = e,
                    Some(_) => {
                        if let Some(c) = run.cuts.pop() {
                            run.cuts[0].dirs[0] = c.dirs[0];
                        }
                        break;
                    }
                    None => {
                        run.ends = Some([(all[start[0]].0, start[1]), (link, 1 - from)]);
                        break;
                    }
                }
            }
            out.push(run);
        }
        out
    }

    /// The unit direction in which a link leaves one of its ends.
    fn out_of(&self, (link, end): (usize, usize)) -> Vec3 {
        let e = self.g.links[link].ends;
        unit(&sub(self.rest.pos(e[1 - end]), self.rest.pos(e[end])))
    }

    /// The node in front of a strip's end. An edge in pieces may have none on those next to it.
    fn node_at(&self, (mut link, mut end): (usize, usize)) -> usize {
        for _ in 0..self.g.links.len() {
            let n = &self.g.nodes[self.g.at[link][end]];
            let Some(&on) = n.links.iter().find(|l| **l != link).filter(|l| n.kind == NodeKind::Turn && self.t.strips[**l].is_empty()) else { break };
            (link, end) = (on, usize::from(self.g.links[on].ends[0] == n.v));
        }
        self.g.at[link][end]
    }

    /// What lies between section `b` of a run and the next, `paint` being the side whose look the strip has.
    fn bay(&self, run: &Run, b: usize, paint: usize) -> Result<Bay, Stop> {
        let (from, to) = (run.cuts[b].ids, run.cuts[(b + 1) % run.cuts.len()].ids);
        let (link, turned) = run.links[b];
        let lost = |v: u32| thin_at(*self.rest.pos(v));
        // On the right the triangles beside the band run along it, on the left against it.
        let (mut left, mut by_left) = self.rest.along(to[0], from[0]).ok_or_else(|| lost(from[0]))?;
        left.reverse();
        by_left.reverse();
        let (right, by_right) = self.rest.along(from[1], to[1]).ok_or_else(|| lost(from[1]))?;
        let (lines, beside) = ([left, right], [by_left, by_right]);
        let (ids, tris) = (&lines[paint], &beside[paint]);
        // The look of the triangle in the middle of the line.
        let steps: Vec<f64> = ids.windows(2).map(|w| distance(self.rest.pos(w[0]), self.rest.pos(w[1]))).collect();
        let (half, mut gone) = (steps.iter().sum::<f64>() / 2.0, 0.0);
        let middle = steps.iter().position(|s| {
            gone += s;
            gone >= half
        });
        let look = middle.map(|k| tris[k]).or_else(|| self.rest.round(ids[0]).first().copied()).ok_or_else(|| lost(ids[0]))?;
        let whole = (1..tris.len()).all(|k| self.rest.alike(ids[k], tris[k - 1], tris[k]));
        Ok(Bay { link, way: self.out_of((link, usize::from(turned))), lines, beside, look, whole })
    }

    /// The triangle beside a stretch's line on this side, at its first corner (`x` 1) or its last (0).
    fn beside(&self, b: &Bay, side: usize, x: usize) -> u32 {
        let l = &b.beside[side];
        let at = if x == 1 { l.first() } else { l.last() };
        at.or(self.rest.round(b.lines[side][0]).first()).copied().unwrap_or(b.look)
    }

    /// The edge as the section has it that begins (`x` 1) or ends (0) stretch `b` of a run, told from the corner `at`, or from the link's own.
    fn bend(&self, run: &Run, b: usize, x: usize, at: Option<u32>, ft: f64) -> Bend {
        let ((link, turned), l) = (run.links[b], &self.g.links[run.links[b].0]);
        let [p, q] = l.ends.map(|v| self.rest.pos(v));
        let along = unit(&sub(q, p));
        let into = |side: usize| {
            let third = self.m.tris[l.sides[side] as usize].v.into_iter().find(|v| !l.ends.contains(v)).unwrap_or(l.ends[0]);
            unit_recip_or_zero(&square(&sub(self.rest.pos(third), p), &along))
        };
        let own = self.g.links[link].ends[usize::from(turned == (x == 1))];
        Bend { on: *self.rest.pos(at.unwrap_or(own)), into: [0, 1].map(|side| into(side ^ usize::from(turned))), ft }
    }

    /// The section between two places of a strip along `way`, laid square to the edge at the first of them, and what the strip has of it
    /// where its places are spread evenly. `bend`: the edge there, where `dirs` may be those of other faces.
    fn swept(&self, p: [&Vec3; 2], dirs: &[Vec3; 2], way: &Vec3, n: usize, bend: Option<&Bend>) -> Result<(Vec<Vec3>, Seen), Stop> {
        let skew = dot(&sub(p[1], p[0]), way);
        let (dirs, to) = (dirs.each_ref().map(|d| unit_square_to(d, way)), add_scaled(p[1], way, -skew));
        let handles = bend.and_then(|b| b.handles(p, &dirs, way));
        let (flat, runs) = match &handles {
            Some((h, _)) => section_by_handles(&[*p[0], to], h, n as f64, self.what)?,
            None => (arc_section(p[0], &dirs[0], &to, &dirs[1], n as f64, Some(self.what))?, arc_tangents(p[0], &dirs[0], &to, &dirs[1], n as f64, Some(self.what))?),
        };
        let mut gone = vec![0.0];
        flat.windows(2).for_each(|w| gone.push(gone[gone.len() - 1] + distance(&w[0], &w[1])));
        let along = (0..=n).map(|k| skew * k as f64 / n as f64).collect();
        Ok((flat, Seen { askew: handles.is_some_and(|h| h.1), dirs, runs, gone, along }))
    }

    /// How a run's first section (`x` 1) or last (0) stands, at the link and end that it has there. None where the face across has its
    /// places already.
    fn stand(&self, at: (usize, usize), x: usize, turned: bool, ids: [u32; 2], way: &Vec3) -> Option<Stand> {
        let p = ids.map(|v| self.rest.pos(v));
        let upright = Some(Stand::Plane(squarest(p, way)));
        match self.closed.get(&at) {
            // Two strips that close the corner alone over a crack along the plain edge between them: as without the crack, each ends in the
            // plane through the corner and both places.
            Some(Closing { node, beside: Some([o, r]) }) if o == r && self.same_corners(at, *o) => {
                let v = self.rest.pos(self.g.nodes[*node].v);
                let through = unit_recip_or_zero(&cross(&sub(p[0], v), &sub(p[1], v)));
                if dot(&through, way).abs() > LEAST_ACROSS { Some(Stand::Plane(through)) } else { upright }
            }
            Some(Closing { node, beside: Some([l, r]) }) => {
                let beside = if turned { [r, l] } else { [l, r] }.map(|e| self.out_of(*e));
                Some(Stand::Even { node: *self.rest.pos(self.g.nodes[*node].v), out: if x == 1 { 1.0 } else { -1.0 }, beside, crests: ids.map(|v| self.crest(v)) })
            }
            Some(_) => upright,
            None => {
                let n = &self.g.nodes[self.node_at(at)];
                if n.kind != NodeKind::Rim {
                    return None;
                }
                // The rim runs through the edge's end and both lines'.
                let rim = unit_recip_or_zero(&cross(&sub(p[0], self.rest.pos(n.v)), &sub(p[1], self.rest.pos(n.v))));
                if dot(&rim, way).abs() > LEAST_ACROSS { Some(Stand::Plane(rim)) } else { upright }
            }
        }
    }

    /// Whether the strips that end there bend alike and have the same two corners, each on its own side of a crack.
    fn same_corners(&self, at: (usize, usize), other: (usize, usize)) -> bool {
        let places = |e| section_at(self.t, e).map(|s| s.ids.map(|v| self.rest.pos(v)));
        let (Some([a, b]), Some([c, d])) = (places(at), places(other)) else { return false };
        let one = |p: &Vec3, q: &Vec3| distance(p, q) <= FUZZ;
        let bend = |e: (usize, usize)| self.g.links[e.0].bend_deg;
        (bend(at) - bend(other)).abs() <= ALIKE_DEG && ((one(a, d) && one(b, c)) || (one(a, c) && one(b, d)))
    }

    /// The sharpest plain edge that comes up to a corner of the lines: the way it would go on there, and how sharp it is, from 0 for a
    /// gentle one to 1. None where the faces round it bend less.
    fn crest(&self, v: u32) -> Option<(Vec3, f64)> {
        let round = self.rest.round(v);
        let facing = |t: u32| Some(self.rest.area(t)).filter(|_| self.rest.low(t) > FUZZ).map(|a| unit(&a));
        let bend = |t: &u32| {
            let w = self.rest.after(*t, v, 1);
            let u = round.iter().find(|u| self.rest.after(**u, v, 2) == w)?;
            Some((w, acos(dot(&facing(*t)?, &facing(*u)?).clamp(-1.0, 1.0)) / DEG))
        };
        let (w, deg) = round.iter().filter_map(bend).max_by(|a, b| a.1.total_cmp(&b.1)).filter(|x| x.1 > GENTLE_DEG)?;
        Some((unit(&sub(self.rest.pos(v), self.rest.pos(w))), ((deg - GENTLE_DEG) / (SMOOTH_CREASE_DEG - GENTLE_DEG)).min(1.0)))
    }

    /// Sets the places of a section laid square to the edge along it.
    fn set(flat: &[Vec3], seen: &mut Seen, way: &Vec3, stand: &Stand) {
        let last = flat.len() - 1;
        match stand {
            Stand::Even { node, out, beside, crests } => {
                let away = scale(way, *out);
                let (all, across) = (seen.along[last], seen.gone[last]);
                // How far along the edge it goes over the whole way across, at the pace it has at its first place and at its last.
                let pace = [0, 1].map(|end| {
                    let Some((crest, sharp)) = &crests[end] else { return all };
                    let into = if end == 0 { 1.0 } else { -1.0 };
                    let gone = into * dot(crest, &seen.runs[end * last]);
                    let steep = if gone > 0.0 { (dot(crest, way) / gone).clamp(-STEEPEST, STEEPEST) } else { return all };
                    all + sharp * (into * steep * across - all)
                });
                for k in 1..last {
                    let share = k as f64 / last as f64;
                    let left = 1.0 - share;
                    let even = out * if pace == [all; 2] { seen.along[k] } else { all * share * share * (3.0 - 2.0 * share) + share * left * (pace[0] * left - pace[1] * share) };
                    // The plane that halves the angle to the next strip on one side holds all of that half of the section, and the other
                    // half less and less: at its far end that strip is none of its concern.
                    let held = |(o, near): (&Vec3, f64)| {
                        let across = sub(&away, o);
                        let least = -dot(&sub(&flat[k], node), &across) / dot(&away, &across);
                        if least.is_finite() { (least - even).max(0.0) * (2.0 * near).min(1.0) } else { 0.0 }
                    };
                    seen.along[k] = out * (even + held((&beside[0], 1.0 - share)).max(held((&beside[1], share))));
                }
            }
            Stand::Plane(n) if dot(way, n).abs() > LEAST_ACROSS => (1..last).for_each(|k| seen.along[k] = dot(&sub(&flat[0], &flat[k]), n) / dot(way, n)),
            Stand::Plane(_) => {}
        }
    }

    /// Section `i` of a run: its places, and what the stretches before and after it have of it.
    fn made(&self, run: &Run, bays: &[Bay], i: usize) -> Result<Made, Stop> {
        let (cut, sides) = (&run.cuts[i], around(run, i));
        let p = cut.ids.map(|v| self.rest.pos(v));
        let empty = || [vec![], vec![]];
        let none = |at: Vec<Vec3>, share: Vec<f64>, seen: [Option<Seen>; 2]| Made { at, share, seen, own: empty(), lit: empty(), as_before: [false; 2], corners: [vec![], vec![]], maps: [None, None], one_picture: [false; 2], goes_on: false };
        if cut.is_point() {
            return Ok(none(vec![*p[0]], vec![0.0], [None, None]));
        }
        let n = cut.segments;
        let mut seen = [None, None];
        let mut ways = [[0.0; 3]; 2];
        let mut flats = [vec![], vec![]];
        let joint = matches!(sides, [Some(a), Some(b)] if bays[a].link != bays[b].link);
        let mut corner = None;
        for (x, b) in sides.iter().enumerate().filter_map(|(x, b)| Some((x, (*b)?))) {
            ways[x] = bays[b].way;
            let end = run.ends.filter(|_| sides[1 - x].is_none()).map(|ends| self.g.nodes[self.node_at(ends[1 - x])].v);
            let bend = self.bend(run, b, x, end, cut.ft);
            let (flat, s) = self.swept(p, &cut.dirs[x], &ways[x], n, Some(&bend))?;
            (flats[x], seen[x]) = (flat, Some(s));
            corner = Some(bend.on);
        }
        // Two strips that turn into each other meet in the plane through the corner and both places, if one lies far off a strip's side:
        // seen from there both have the same section. Else in the plane as nearly square to both as can be, which is that same one.
        let askew = seen.iter().flatten().any(|s| s.askew);
        if joint {
            seen.iter_mut().flatten().for_each(|s| s.askew = askew);
        }
        let through = corner.filter(|_| joint && askew).map(|c| unit_recip_or_zero(&cross(&sub(p[0], &c), &sub(p[1], &c))));
        let through = through.filter(|n| ways.iter().all(|w| dot(w, n).abs() > LEAST_ACROSS));
        let mut places: Vec<Vec<Vec3>> = vec![];
        for x in 0..2 {
            let Some(s) = &mut seen[x] else { continue };
            let stand = if joint {
                Some(Stand::Plane(through.unwrap_or_else(|| squarest(p, &unit_recip_or_zero(&add(&ways[0], &ways[1]))))))
            } else if let (None, Some(ends)) = (sides[1 - x], &run.ends) {
                let e = 1 - x;
                match self.stand(ends[e], x, run.links[e * (run.links.len() - 1)].1, cut.ids, &ways[x]) {
                    None => return self.ready(cut, &ways[x], x, seen).map(|(at, share, seen)| none(at, share, seen)),
                    stand => stand,
                }
            } else {
                None
            };
            if let Some(stand) = stand {
                Self::set(&flats[x], s, &ways[x], &stand);
            }
            places.push((0..=n).map(|k| add_scaled(&flats[x][k], &ways[x], s.along[k])).collect());
        }
        // Where two links meet both come to the same places, but for how far their bends differ. If that is far, as between a strip that
        // fills and one that takes away, each has one of its own next to it.
        let mut at = places[0].clone();
        if let [a, b] = &places[..] {
            at = a.iter().zip(b).map(|(a, b)| mid(a, b)).collect();
            let far = a.iter().zip(b).any(|(a, b)| distance(a, b) > 2.0 * ASKEW_FT);
            seen.iter_mut().flatten().for_each(|s| s.askew |= far);
        }
        (at[0], at[n]) = (*p[0], *p[1]);
        Ok(none(at, (0..=n).map(|k| k as f64 / n as f64).collect(), seen))
    }

    /// A strip's end where the face across has it on its outline: the places are that face's corners from the one line to the other.
    fn ready(&self, cut: &Cut, way: &Vec3, x: usize, mut seen: [Option<Seen>; 2]) -> Result<(Vec<Vec3>, Vec<f64>, [Option<Seen>; 2]), Stop> {
        let [l, r] = cut.ids;
        let found = if x == 1 { self.rest.along(l, r) } else { self.rest.along(r, l) };
        let Some((mut ids, _)) = found else { return Err(thin_at(*self.rest.pos(l))) };
        if x == 0 {
            ids.reverse();
        }
        let at: Vec<Vec3> = ids.iter().map(|v| *self.rest.pos(*v)).collect();
        let n = at.len() - 1;
        let mut share: Vec<f64> = (0..=n).map(|k| k as f64 / n as f64).collect();
        if let Some(s) = &mut seen[x] {
            if n != cut.segments {
                // The line has more corners, where it runs over an edge of that face: each by how far across it is.
                let mut gone = vec![0.0];
                at.windows(2).for_each(|w| gone.push(gone[gone.len() - 1] + distance(&w[0], &w[1])));
                share = gone.iter().map(|g| g / gone[n]).collect();
                let of = |l: &[Vec3], share: f64| {
                    let k = ((share * cut.segments as f64) as usize).min(cut.segments - 1);
                    unit(&lerp(&l[k], &l[k + 1], share * cut.segments as f64 - k as f64))
                };
                s.runs = share.iter().map(|f| of(&s.runs, *f)).collect();
                s.gone = share.iter().map(|f| f * s.gone[cut.segments]).collect();
            }
            s.along = at.iter().map(|p| dot(&sub(p, &at[0]), way)).collect();
        }
        Ok((at, share, seen))
    }

    /// The strip's own normals at section `i`, as the stretch before it has them and as the one after: square to the section and to the way
    /// the strip goes on from there. Where it ends, square to the edge.
    fn own(&self, run: &Run, bays: &[Bay], made: &[Made], waists: &[Vec<Waist>], i: usize) -> [Vec<Vec3>; 2] {
        let sides = around(run, i);
        let mut own = [0, 1].map(|x| {
            let (Some(b), Some(s)) = (sides[x], &made[i].seen[x]) else { return vec![] };
            let way = &bays[b].way;
            let to = &made[if x == 1 { (b + 1) % made.len() } else { b }];
            let waist = if x == 1 { waists[b].first() } else { waists[b].last() };
            let normal = |k: usize| {
                let there = waist.map_or_else(|| to.place(made[i].share[k]), |w| w.at[k]);
                let on = scale(&sub(&there, &made[i].at[k]), if x == 1 { 1.0 } else { -1.0 });
                let ends = sides[1 - x].is_none() || !(dot(&on, way) > LEAST_ACROSS * len(&on));
                unit(&cross(&s.runs[k], if ends { way } else { &on }))
            };
            (0..made[i].at.len()).map(normal).collect::<Vec<Vec3>>()
        });
        if let [Some(a), Some(b)] = sides {
            // Two strips that turn into each other over a sharp edge have an edge between them, but over gentle ones none.
            let gentle = [a, b].iter().all(|b| self.g.links[bays[*b].link].bend_deg <= SMOOTH_CREASE_DEG);
            let near = |a: &Vec3, b: &Vec3| dot(a, b) >= cos(SMOOTH_CREASE_DEG * DEG);
            if !own[0].is_empty() && (gentle || near(&bays[a].way, &bays[b].way) || own[0].iter().zip(&own[1]).all(|(a, b)| near(a, b))) {
                own[0] = own[0].iter().zip(&own[1]).map(|(a, b)| unit(&add(a, b))).collect();
                own[1] = own[0].clone();
            }
        }
        own
    }

    /// The light at a place `x` of a strip over an edge whose two faces were lit as one surface: as it was over the edge there, and as
    /// much nearer to that of either face as the place is to the strip's line on it. `lines`: the strip's two places there with the faces'
    /// light. None where each face had a light of its own, or one that comes from behind the strip; in between, a part of each.
    fn light_before(&self, link: usize, lines: [(&Vec3, Vec3); 2], x: &Vec3, own: &Vec3) -> Option<Vec3> {
        let l = &self.g.links[link];
        let [a, b] = l.ends.map(|v| self.rest.pos(v));
        let edge = sub(b, a);
        let far = |p: &Vec3| (dot(&sub(p, a), &edge) / dot(&edge, &edge)).clamp(0.0, 1.0);
        let faces = |far: f64| {
            l.sides.map(|t| {
                let t = &self.m.tris[t as usize];
                let [p, q] = l.ends.map(|v| t.c[t.v.iter().position(|w| *w == v).unwrap_or(0)].normal);
                unit_recip_or_zero(&lerp(&unit_recip_or_zero(&p), &unit_recip_or_zero(&q), far))
            })
        };
        let mean = |far: f64| {
            let [m, n] = faces(far);
            unit_recip_or_zero(&add(&m, &n))
        };
        let [m, n] = faces(far(x));
        let part = as_one(&m, &n);
        if part == 0.0 {
            return None;
        }
        let along = unit(&edge);
        let share = shares(&square(&sub(x, a), &along), &lines.map(|(p, _)| square(&sub(p, a), &along))).unwrap_or([0.5; 2]);
        let light = (0..2).fold(mean(far(x)), |sum, k| add_scaled(&sum, &sub(&lines[k].1, &mean(far(lines[k].0))), share[k].clamp(0.0, 1.0)));
        let light = unit_recip_or_zero(&lerp(own, &unit_recip_or_zero(&light), part));
        (dot(&light, own) > LEAST_LIT).then_some(light)
    }

    /// What a section is lit by in the stretch before it and the one after, and whether that is the light that was there before.
    fn lit(&self, run: &Run, bays: &[Bay], made: &Made, i: usize) -> ([Vec<Vec3>; 2], [bool; 2]) {
        let (cut, sides, last) = (&run.cuts[i], around(run, i), made.at.len() - 1);
        let mut before = [false; 2];
        let lit = [0, 1].map(|x| {
            let (own, Some(b)) = (&made.own[x], sides[x].map(|b| &bays[b])) else { return vec![] };
            if !self.round || own.is_empty() {
                return own.clone();
            }
            let line = |side: usize| (&made.at[side * last], unit_recip_or_zero(&self.rest.corner(self.beside(b, side, x), cut.ids[side]).normal));
            let light = |(at, own): (&Vec3, &Vec3)| self.light_before(b.link, [line(0), line(1)], at, own);
            match made.at.iter().zip(own).map(light).collect::<Option<Vec<Vec3>>>() {
                Some(l) => {
                    before[x] = true;
                    l
                }
                None => own.clone(),
            }
        });
        (lit, before)
    }

    /// The sections a strip has of its own on a stretch where the one before or after is askew: each as near to that as both lines run
    /// beside the edge, one in the middle where there isn't room for two, and none where the strip runs nearly straight past it.
    fn waists(&self, run: &Run, bays: &[Bay], made: &[Made], b: usize) -> Result<Vec<Waist>, Stop> {
        let next = (b + 1) % made.len();
        let (from, to, bay) = (&made[b], &made[next], &bays[b]);
        let (last, way) = (from.at.len() - 1, &bay.way);
        let askew = [&from.seen[1], &to.seen[0]].map(|s| s.as_ref().is_some_and(|s| s.askew));
        if !self.round || last < 2 || to.at.len() != from.at.len() || askew == [false; 2] {
            return Ok(vec![]);
        }
        let on = self.rest.pos(self.g.links[bay.link].ends[0]);
        let far = |p: &Vec3| dot(&sub(p, on), way);
        // Each line by how far along the edge its corners lie, and how far off it which way.
        let lines = bay.lines.each_ref().map(|l| l.iter().map(|v| self.rest.pos(*v)).map(|p| (far(p), square(&sub(p, on), way))).collect::<Vec<(f64, Vec3)>>());
        let places = |m: &Made| m.at.iter().map(far).fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], x| [a.min(x), b.max(x)]);
        let (lo, hi) = (places(from), places(to));
        let middle = (lo[1] + hi[0]) / 2.0;
        // The leg of a line at a place along the edge, and how far along that leg it is.
        let leg = |side: usize, x: f64| {
            let l = &lines[side];
            let k = (0..l.len() - 1).find(|k| l[*k].0 <= x && x <= l[k + 1].0)?;
            Some((k, if l[k + 1].0 > l[k].0 { (x - l[k].0) / (l[k + 1].0 - l[k].0) } else { 0.0 }))
        };
        let off = |side: usize, x: f64| leg(side, x).map(|(k, f)| lerp(&lines[side][k].1, &lines[side][k + 1].1, f));
        // The width changes evenly from section to section.
        let [m, n] = [(from, lo), (to, hi)].map(|(_, at)| (at[0] + at[1]) / 2.0);
        let wide = |x: f64| run.cuts[b].ft + (run.cuts[next].ft - run.cuts[b].ft) * ((x - m) / (n - m)).clamp(0.0, 1.0);
        let (Some(l), Some(r)) = (off(0, middle), off(1, middle)) else { return Ok(vec![]) };
        let level = [l, r].map(|o| scale(&o, 1.0 / wide(middle)));
        if !(lo[1] < hi[0]) || level.iter().any(|o| (len(o) - 1.0).abs() > BESIDE_SHARE) {
            return Ok(vec![]);
        }
        // How far from the middle toward an end both lines run beside the edge, and nothing of the section there comes in the way.
        let reach = |end: usize| {
            let line = |side: usize| {
                let astray = |x: &(f64, Vec3)| distance(&x.1, &scale(&level[side], wide(x.0))) / (BESIDE_SHARE / 4.0 * wide(x.0));
                let mut had = (middle, 0.0);
                let own: Vec<&(f64, Vec3)> = if end == 0 { lines[side].iter().rev().filter(|x| x.0 < middle).collect() } else { lines[side].iter().filter(|x| x.0 > middle).collect() };
                for x in own {
                    let now = astray(x);
                    if now > 1.0 {
                        return had.0 + (x.0 - had.0) * (1.0 - had.1) / (now - had.1);
                    }
                    had = (x.0, now);
                }
                had.0
            };
            if end == 0 { line(0).max(line(1)).max(lo[1]) } else { line(0).min(line(1)).min(hi[0]) }
        };
        let ([a, z], clear) = ([reach(0), reach(1)], CLEAR_SHARE * wide(middle));
        let at = match askew {
            [true, true] if z - a >= 4.0 * clear => vec![a + clear, z - clear],
            _ if z - a < 2.0 * clear => vec![],
            [true, true] => vec![(a + z) / 2.0],
            [true, false] => vec![a + clear],
            _ => vec![z - clear],
        };
        let mut out = vec![];
        for x in at {
            let (Some(l), Some(r)) = (leg(0, x), leg(1, x)) else { continue };
            let there = |side: usize, (k, f): (usize, f64)| {
                let o = lerp(&lines[side][k].1, &lines[side][k + 1].1, f);
                let light = [bay.lines[side][k], bay.lines[side][k + 1]].map(|v| unit_recip_or_zero(&self.rest.corner(bay.beside[side][k], v).normal));
                (add(&add_scaled(on, way, x), &o), scale(&unit(&o), -1.0), unit_recip_or_zero(&lerp(&light[0], &light[1], f)))
            };
            let ((p, d, m), (q, e, n)) = (there(0, l), there(1, r));
            let (at, seen) = self.swept([&p, &q], &[d, e], way, last, None)?;
            let straight = |k: usize| {
                let (a, b) = (&from.at[k], &to.at[k]);
                distance(&at[k], &lerp(a, b, (x - far(a)) / (far(b) - far(a)))) <= ASKEW_FT
            };
            if !(1..last).all(straight) {
                out.push(Waist { at, seen, faces: [m, n], corners: vec![] });
            }
        }
        Ok(out)
    }

    /// The corners of a stretch's own sections: their light, and the picture as it lies on the face beside the middle of the stretch.
    fn dress_waists(&self, bay: &Bay, [from, to]: [&Made; 2], paint: usize, waists: &mut [Waist]) {
        let map_of = |side: usize, t: u32| self.rest.m.tris[t as usize].v.into_iter().find(|v| bay.lines[side].contains(v)).map(|v| self.rest.map(v, t));
        let (last, far) = (from.at.len() - 1, 1 - paint);
        let other = bay.beside[far].get(bay.beside[far].len() / 2).filter(|_| from.one_picture[1] && to.one_picture[0]).and_then(|t| map_of(far, *t));
        let at: Vec<Vec<Vec3>> = waists.iter().map(|w| w.at.clone()).collect();
        for (i, w) in waists.iter_mut().enumerate() {
            let Some(map) = map_of(paint, bay.look) else { continue };
            let laid = |map: &Map, k: usize| map.clone().moved(&sub(&at[i][k], &map.at.pos));
            let map = laid(&map, paint * last);
            let over = other.as_ref().map(|o| laid(o, far * last).at.uv);
            // On to the section on its inner side: the strip's own surface runs that way.
            let on = |k: usize| {
                let there = if i + 1 < at.len() { sub(&at[i + 1][k], &at[i][k]) } else if i > 0 { sub(&at[i][k], &at[i - 1][k]) } else { bay.way };
                if dot(&there, &bay.way) > LEAST_ACROSS * len(&there) { there } else { bay.way }
            };
            let corner = |k: usize| {
                let gone = (w.seen.gone[k] - w.seen.gone[paint * last]).abs();
                let off = scale(&w.seen.dirs[paint], gone);
                let uv = match &over {
                    Some(there) => [0, 1].map(|j| map.at.uv[j] + (there[j] - map.at.uv[j]) * gone / w.seen.gone[last]),
                    None => map.uv(&off),
                };
                let own = unit(&cross(&w.seen.runs[k], &on(k)));
                let normal = self.light_before(bay.link, [(&at[i][0], w.faces[0]), (&at[i][last], w.faces[1])], &at[i][k], &own).unwrap_or(own);
                Corner { pos: at[i][k], uv: uv.map(fround), normal, extra: map.trailer(&off) }
            };
            w.corners = (0..=last).map(corner).collect();
        }
    }

    /// The map of the painted side at a section for one of its stretches.
    fn map_at(&self, v: u32, b: &Bay, paint: usize, x: usize) -> Map {
        if b.whole {
            return self.rest.map(v, self.beside(b, paint, x));
        }
        // No section where the face changes its look: the stretch has that of its middle, carried on to both ends.
        let from = self.rest.m.tris[b.look as usize].v.into_iter().find(|v| b.lines[paint].contains(v)).unwrap_or(v);
        self.rest.map(from, b.look).moved(&sub(self.rest.pos(v), self.rest.pos(from)))
    }

    /// The map of the face across the edge at a section, where one picture is laid flat over both.
    fn across(&self, cut: &Cut, b: &Bay, paint: usize, x: usize, map: &Map, seen: &Seen) -> Option<Map> {
        let (far, last) = (1 - paint, seen.along.len() - 1);
        let t = self.beside(b, far, x);
        if self.rest.m.tris[t as usize].attr != self.rest.m.tris[b.look as usize].attr || self.rest.corner(t, cut.ids[far]).extra != map.at.extra {
            return None;
        }
        let other = self.rest.map(cut.ids[far], t);
        // Both carried on to the edge, at the painted side's place along it.
        let skew = seen.along[far * last] - seen.along[paint * last];
        let here = map.uv(&scale(&seen.dirs[paint], cut.ft));
        let there = other.uv(&add_scaled(&scale(&seen.dirs[far], cut.ft), &b.way, -skew));
        let one = |k: usize| (here[k] - there[k]).abs() <= ONE_PICTURE && dot(&sub(&map.grow[k], &other.grow[k]), &b.way).abs() <= ONE_PICTURE;
        (one(0) && one(1)).then_some(other)
    }

    /// A section's corners in the stretch before it and the one after, with their places, light, picture and trailer; the maps they go by;
    /// whether one picture lies over both faces, and whether paint and picture go on over it.
    #[allow(clippy::type_complexity)]
    fn dressed(&self, run: &Run, bays: &[Bay], paint: usize, i: usize, made: &Made) -> ([Vec<Corner>; 2], [Option<Map>; 2], [bool; 2], bool) {
        let (cut, sides) = (&run.cuts[i], around(run, i).map(|b| b.map(|b| &bays[b])));
        let last = made.at.len() - 1;
        let maps = [0, 1].map(|x| sides[x].map(|b| self.map_at(cut.ids[paint], b, paint, x)));
        // How far from the painted line a place lies as one stretch has it, across the strip and along it.
        let off = |x: usize, k: usize| made.seen[x].as_ref().map_or(([0.0; 3], 0.0, 0.0), |s| (s.dirs[paint], (s.gone[k] - s.gone[paint * last]).abs(), s.along[k] - s.along[paint * last]));
        let alone = |x: usize, k: usize| {
            let (dir, gone, along) = off(x, k);
            add_scaled(&scale(&dir, gone), &sides[x].map_or([0.0; 3], |b| b.way), along)
        };
        // Over a turn every line of the picture stays as far from the strip's side as it is before and after.
        let together = |k: usize| {
            let ([(a, g, _), (b, h, _)], [Some(l), Some(m)]) = ([off(0, k), off(1, k)], &sides) else { return alone(0, k) };
            if l.link == m.link { alone(0, k) } else { scale(&add(&a, &b), (g + h) / 2.0 / (1.0 + dot(&a, &b)).max(LEAST_TURN)) }
        };
        let far = (1 - paint) * last;
        let goes_on = match (&sides, &maps) {
            ([Some(a), Some(b)], [Some(m), Some(n)]) => {
                let (o, attr) = (together(far), |b: &Bay| &self.rest.m.tris[b.look as usize].attr);
                let ([p, q], r) = ([m.uv(&o), n.uv(&o)], m.at.uv);
                let apart = |a: &Vec2, b: &Vec2| (a[0] - b[0]).abs() + (a[1] - b[1]).abs();
                a.whole && b.whole && attr(a) == attr(b) && same_picture(&m.at, &n.at) && apart(&p, &q) <= LIKE_MAPS * apart(&p, &r) + ONE_PICTURE
            }
            _ => false,
        };
        let others = [0, 1].map(|x| self.across(cut, sides[x]?, paint, x, maps[x].as_ref()?, made.seen[x].as_ref()?));
        // One picture over both faces only where it is so on both sides of the section, else the map would jump there.
        let flat_over = |x: usize| if goes_on { others.iter().all(Option::is_some) } else { others[x].is_some() };
        let shown = |x: usize, k: usize| -> (Vec2, Vec<u8>) {
            let Some(map) = &maps[x] else { return ([0.0; 2], vec![]) };
            let o = if goes_on { together(k) } else { alone(x, k) };
            let uv = match (&others[x], &made.seen[x], sides[x]) {
                (Some(other), Some(s), Some(b)) if flat_over(x) => {
                    let ahead = |k: usize| scale(&b.way, s.along[k] - s.along[paint * last]);
                    let gone = off(x, k).1 / off(x, far).1;
                    let (p, q) = (map.uv(&ahead(k)), other.uv(&sub(&ahead(k), &ahead(far))));
                    [0, 1].map(|j| p[j] + (q[j] - p[j]) * gone)
                }
                _ => map.uv(&o),
            };
            (uv, map.trailer(&o))
        };
        let corners = |x: usize| -> Vec<Corner> {
            let Some(b) = sides[x] else { return vec![] };
            let corner = |k: usize| {
                let (mut uv, extra) = shown(x, k);
                if goes_on {
                    let other = shown(1 - x, k).0;
                    uv = [0, 1].map(|j| (uv[j] + other[j]) / 2.0);
                }
                let own = made.lit[x].get(k).copied().unwrap_or(b.way);
                let side = usize::from(k > 0);
                let normal = if made.at.len() > 1 && (k == 0 || k == last) { self.rest.light(self.beside(b, side, x), cut.ids[side], &own, SMOOTH_CREASE_DEG) } else { own };
                Corner { pos: made.at[k], uv: uv.map(fround), normal, extra }
            };
            (0..=last).map(corner).collect()
        };
        ([0, 1].map(corners), maps, [0, 1].map(flat_over), goes_on)
    }

    /// Builds one run's strip.
    fn build(&self, run: &Run, out: &mut Strips) -> Result<(), Stop> {
        // The side of the run that has the lowest of the old triangles beside its edges.
        let lowest = |side: usize| run.links.iter().map(|(l, turned)| self.g.links[*l].sides[side ^ usize::from(*turned)]).min();
        let paint = usize::from(lowest(1) < lowest(0));
        let bays = (0..run.links.len()).map(|b| self.bay(run, b, paint)).collect::<Result<Vec<Bay>, Stop>>()?;
        let mut made = (0..run.cuts.len()).map(|i| self.made(run, &bays, i)).collect::<Result<Vec<Made>, Stop>>()?;
        let mut waists = (0..bays.len()).map(|b| self.waists(run, &bays, &made, b)).collect::<Result<Vec<Vec<Waist>>, Stop>>()?;
        let own: Vec<[Vec<Vec3>; 2]> = (0..made.len()).map(|i| self.own(run, &bays, &made, &waists, i)).collect();
        for (i, (m, own)) in made.iter_mut().zip(own).enumerate() {
            m.own = own;
            (m.lit, m.as_before) = self.lit(run, &bays, m, i);
            (m.corners, m.maps, m.one_picture, m.goes_on) = self.dressed(run, &bays, paint, i, m);
        }
        for (b, w) in waists.iter_mut().enumerate() {
            self.dress_waists(&bays[b], [&made[b], &made[(b + 1) % made.len()]], paint, w);
        }
        self.fill(run, &bays, &made, &waists, paint, &mut out.polys);
        for (e, at) in run.ends.iter().flatten().enumerate() {
            let (x, i) = (1 - e, e * (made.len() - 1));
            let (m, cut, b) = (&made[i], &run.cuts[i], &bays[e * (bays.len() - 1)]);
            let Some(map) = m.maps[x].clone().filter(|_| !cut.is_point()) else { continue };
            // Lit as the faces are where the ring's patch can go by it, else by the strip: by the light of a smooth surface it can't.
            let mut ring: Vec<Corner> = m.corners[x].iter().zip(&m.own[x]).map(|(c, own)| Corner { normal: *own, ..c.clone() }).collect();
            for (side, k) in [(0, 0), (1, ring.len() - 1)].into_iter().filter(|_| !m.as_before[x]) {
                ring[k].normal = self.rest.light(self.beside(b, side, x), cut.ids[side], &m.own[x][k], GENTLE_DEG);
            }
            let mut light: Vec<Vec3> = m.corners[x].iter().map(|c| c.normal).collect();
            if e == 0 {
                ring.reverse();
                light.reverse();
            }
            if m.as_before[x] {
                out.light.insert(*at, light);
            }
            out.ends.insert(*at, ring);
            out.looks.insert(*at, Look { attr: self.rest.m.tris[b.look as usize].attr.clone(), map, round: self.round });
        }
        Ok(())
    }

    /// The strip's faces, from each section that is needed to the next.
    fn fill(&self, run: &Run, bays: &[Bay], made: &[Made], waists: &[Vec<Waist>], paint: usize, out: &mut Vec<Poly>) {
        let n = made.len();
        // A run that leads back to itself is begun at a section that is needed, and ends in it again.
        let first = if run.ends.is_some() { 0 } else { (0..n).find(|i| !goes_straight(&[&made[(i + n - 1) % n], &made[*i], &made[(i + 1) % n]])).unwrap_or(0) };
        let last = if run.ends.is_some() { n - 1 } else { n };
        let all: Vec<&Made> = (0..=last).map(|i| &made[(first + i) % n]).collect();
        let (mut i, mut free) = (0, 0);
        while i < last {
            let own = &waists[(first + i) % n];
            if !own.is_empty() {
                self.stretch_over([all[i], all[i + 1]], own, &bays[(first + i) % n], paint, out);
                i += 1;
                continue;
            }
            // Up to the next stretch with sections of its own.
            if free <= i {
                free = (i..last).find(|k| !waists[(first + k) % n].is_empty()).unwrap_or(last);
            }
            // As far as it runs straight on: in ever longer steps, and back in ever shorter ones.
            let (mut to, mut step) = (i + 1, 1);
            while to + step <= free && goes_straight(&all[i..=to + step]) {
                to += step;
                step *= 2;
            }
            while step > 1 {
                step /= 2;
                if to + step <= free && goes_straight(&all[i..=to + step]) {
                    to += step;
                }
            }
            let between: Vec<&Bay> = (i..to).map(|k| &bays[(first + k) % n]).collect();
            self.stretch([all[i], all[to]], &between, paint, out);
            i = to;
        }
    }

    /// The faces between two sections with others of the strip's own between them: the first and the last segment run from the line, which
    /// has no corners for these, to the places inside.
    fn stretch_over(&self, [a, b]: [&Made; 2], own: &[Waist], bay: &Bay, paint: usize, out: &mut Vec<Poly>) {
        let attr = &self.rest.m.tris[bay.look as usize].attr;
        let last = a.at.len() - 1;
        let rows = |k: usize| -> Vec<Corner> {
            let (from, to) = (&a.corners[1][k], &b.corners[0][k]);
            if k == 0 || k == last {
                return self.line(&[bay], usize::from(k > 0), paint, from, to);
            }
            [from].into_iter().chain(own.iter().map(|w| &w.corners[k])).chain([to]).cloned().collect()
        };
        let mut put = |corners: Vec<Corner>| out.push(Poly { corners, attr: attr.clone() });
        for k in 0..last {
            let (left, right) = (rows(k), rows(k + 1));
            if k == 0 || k + 1 == last {
                between(&left, &right, &mut put);
            } else {
                left.windows(2).zip(right.windows(2)).for_each(|(l, r)| between(l, r, &mut put));
            }
        }
    }

    /// The faces between two sections, over all that lies between them.
    fn stretch(&self, [a, b]: [&Made; 2], bays: &[&Bay], paint: usize, out: &mut Vec<Poly>) {
        let attr = &self.rest.m.tris[bays[0].look as usize].attr;
        let (low, high) = (a.row(1, &b.corners[0]), b.row(0, &a.corners[1]));
        let mut put = |mut corners: Vec<Corner>| {
            if !self.round {
                let n = unit_recip_or_zero(&newell(&corners.iter().map(|c| c.pos).collect::<Vec<Vec3>>()));
                corners.iter_mut().for_each(|c| c.normal = n);
            }
            out.push(Poly { corners, attr: attr.clone() });
        };
        let runs_out = match (a.at.len(), b.at.len()) {
            (_, 1) => Some((&b.corners[0][0], &a.corners[1], true)),
            (1, _) => Some((&a.corners[1][0], &b.corners[0], false)),
            _ => None,
        };
        if let Some((point, row, inner, on)) = runs_out.filter(|_| self.round).and_then(|(point, row, on)| Some((point, row, before_point(point, row)?, on))) {
            // From `c` to `d` where the strip goes on to the point, the other way where it comes from it.
            let way = |c: Corner, d: Corner| if on { [c, d] } else { [d, c] };
            for w in row.windows(2) {
                between(&way(w[0].clone(), inner.clone()), &way(w[1].clone(), inner.clone()), &mut put);
            }
            // The rest, on both sides of the line from there to the point, has the faces' light up to it.
            let line = |side: usize, c: &Corner| {
                let (bay, x) = if on { (bays[bays.len() - 1], 0) } else { (bays[0], 1) };
                let ids = &bay.lines[side];
                let normal = self.rest.light(self.beside(bay, side, x), ids[if on { ids.len() - 1 } else { 0 }], &c.normal, SMOOTH_CREASE_DEG);
                let [from, to] = way(c.clone(), Corner { normal, ..point.clone() });
                self.line(bays, side, paint, &from, &to)
            };
            between(&line(0, &row[0]), &[inner.clone()], &mut put);
            between(&[inner], &line(1, &row[row.len() - 1]), &mut put);
            return;
        }
        let (Some(first), Some(last)) = (low.first().zip(high.first()), low.last().zip(high.last())) else { return };
        let left = self.line(bays, 0, paint, &first.0[0], &first.1[0]);
        let right = self.line(bays, 1, paint, &last.0[1], &last.1[1]);
        if low.len() == high.len() {
            for (k, (p, q)) in low.iter().zip(&high).enumerate() {
                let l = if k == 0 { left.clone() } else { vec![p[0].clone(), q[0].clone()] };
                let r = if k + 1 == low.len() { right.clone() } else { vec![p[1].clone(), q[1].clone()] };
                between(&l, &r, &mut put);
            }
            return;
        }
        let (m, n) = (low.len(), high.len());
        let cs: Vec<Corner> = [&low, &high].into_iter().flat_map(|l| l.iter().map(|w| w[0].clone()).chain([l[l.len() - 1][1].clone()])).collect();
        let (rows, others): (Vec<usize>, Vec<usize>) = ((m + 1..m + n + 2).collect(), (0..=m).collect());
        for t in tile(&cs, &rows, &others, 1.0) {
            let corner = |v: usize| vec![cs[v].clone()];
            // Its two ends lie on the strip's lines, which may have corners in between.
            if t.contains(&0) && t.contains(&(m + 1)) {
                between(&left, &corner(t[2]), &mut put);
            } else if t.contains(&m) && t.contains(&(m + n + 1)) {
                between(&corner(if t[1] == m { t[0] } else { t[1] }), &right, &mut put);
            } else {
                put(t.map(|v| cs[v].clone()).to_vec());
            }
        }
    }

    /// The corners along one of the strip's lines from one section's to another's. On the painted side they are the face's own.
    fn line(&self, bays: &[&Bay], side: usize, paint: usize, from: &Corner, to: &Corner) -> Vec<Corner> {
        let mut ids: Vec<(u32, [u32; 2], bool)> = vec![];
        for (k, b) in bays.iter().enumerate() {
            let l = &b.beside[side];
            // The corner of the section left out before this stretch, unless the line stands still there.
            if let (Some(p), Some(q)) = (bays[..k].iter().rev().find_map(|b| b.beside[side].last()), l.first()) {
                ids.push((b.lines[side][0], [*p, *q], b.whole));
            }
            ids.extend((1..l.len()).map(|j| (b.lines[side][j], [l[j - 1], l[j]], b.whole)));
        }
        let mut gone = vec![0.0];
        let mut p = &from.pos;
        for q in ids.iter().map(|x| self.rest.pos(x.0)).chain([&to.pos]) {
            gone.push(gone[gone.len() - 1] + distance(p, q));
            p = q;
        }
        let all = gone[gone.len() - 1];
        let corner = |(k, (v, by, whole)): (usize, &(u32, [u32; 2], bool))| {
            let c = lerp_corner(from, to, gone[k + 1] / all);
            let light = by.map(|t| self.rest.light(t, *v, &c.normal, SMOOTH_CREASE_DEG));
            let normal = unit(&add(&light[0], &light[1]));
            let shown = if side == paint && *whole { self.rest.corner(by[0], *v) } else { &c };
            Corner { pos: *self.rest.pos(*v), normal, uv: shown.uv, extra: shown.extra.clone() }
        };
        [from.clone()].into_iter().chain(ids.iter().enumerate().map(corner)).chain([to.clone()]).collect()
    }
}

/// The corner in which the segments of a strip that runs out come together, on the way from the point to the middle of the section `row`.
/// None where that has one segment, or where it would leave a sliver.
fn before_point(point: &Corner, row: &[Corner]) -> Option<Corner> {
    let n = row.len() - 1;
    let middle = lerp_corner(&row[n / 2], &row[n - n / 2], 0.5);
    let at = |share: f64| Corner { normal: middle.normal, ..lerp_corner(point, &middle, share) };
    let is_thick = |inner: &Corner| {
        let thick = |a: &Corner, b: &Corner| thinness(&[a.pos, b.pos, inner.pos]) == 0.0;
        row.windows(2).all(|w| thick(&w[0], &w[1])) && thick(point, &row[0]) && thick(point, &row[n])
    };
    BEFORE_POINT.into_iter().map(at).find(|inner| n > 1 && is_thick(inner))
}

/// The stretches before and after section `i` of a run, by the number of the section each begins at.
fn around(run: &Run, i: usize) -> [Option<usize>; 2] {
    let n = run.cuts.len();
    match run.ends {
        None => [Some((i + n - 1) % n), Some(i)],
        Some(_) => [i.checked_sub(1), (i + 1 < n).then_some(i)],
    }
}

/// Whether a strip goes straight on from the first of these sections to the last and shows the same all the way, so that it needs none
/// of those between.
fn goes_straight(l: &[&Made]) -> bool {
    let (a, b) = (l[0], l[l.len() - 1]);
    let n = a.at.len();
    let part = |k: usize, p: &Vec3| {
        let way = sub(&b.at[k], &a.at[k]);
        let t = dot(&sub(p, &a.at[k]), &way) / dot(&way, &way);
        if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 }
    };
    let inner = &l[1..l.len() - 1];
    let one = n > 1 && inner.iter().chain([&b]).all(|m| m.at.len() == n && m.share == a.share) && inner.iter().all(|m| m.goes_on);
    let at = |m: &Made, k: usize| lerp_corner(&a.corners[1][k], &b.corners[0][k], part(k, &m.at[k]));
    let even = |m: &Made, k: usize| dot(&at(m, k).normal, &unit_recip_or_zero(&m.corners[0][k].normal)) >= cos(EVEN_LIGHT_DEG * DEG);
    one && inner.iter().all(|m| (0..n).all(|k| distance(&m.at[k], &lerp(&a.at[k], &b.at[k], part(k, &m.at[k]))) <= MIN_EDGE_FT))
        && inner.iter().all(|m| (0..n).all(|k| same_picture(&at(m, k), &m.corners[0][k]) && (!m.as_before[0] || even(m, k))))
}

/// The face between two lines of corners that run the same way, the first on the left: one where it is flat, else the triangles that tile
/// it best.
fn between(left: &[Corner], right: &[Corner], put: &mut impl FnMut(Vec<Corner>)) {
    let mut all: Vec<Corner> = right.iter().chain(left.iter().rev()).cloned().collect();
    // The lines may meet at an end.
    all.dedup_by(|a, b| distance(&a.pos, &b.pos) <= FUZZ);
    while all.len() > 1 && distance(&all[0].pos, &all[all.len() - 1].pos) <= FUZZ {
        all.pop();
    }
    if all.len() < 3 {
        return;
    }
    let places: Vec<Vec3> = all.iter().map(|c| c.pos).collect();
    if left.len().max(right.len()) < 3 || fitted_plane(&places).is_some_and(|p| p.off <= FACE_FLAT_FT) {
        return put(all);
    }
    let cs: Vec<Corner> = left.iter().chain(right).cloned().collect();
    let (l, r): (Vec<usize>, Vec<usize>) = ((0..left.len()).collect(), (left.len()..cs.len()).collect());
    tile(&cs, &l, &r, 1.0).into_iter().for_each(|t| put(t.map(|v| cs[v].clone()).to_vec()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::bevel::one::corners::{Closed, close};
    use crate::build::hull::bevel::one::graph::graph_of;
    use crate::build::hull::bevel::one::lines::Side;
    use crate::build::hull::bevel::one_cases::{block, solid};
    use crate::build::hull::kernel::{Tri, edge_crossing, face_faults, faces_from_corners, signed_volume, to_mesh, triangles_meet};
    use crate::build::hull::surface_walk::Around;
    use crate::geometry::rasterise::mesh_tris;
    use crate::mesh::Mesh;
    use crate::vec3::same_point;
    use std::sync::Arc;

    /// A section by its two places, the left one first, with the directions into the strip, its width and its segments.
    type Cross = ([Vec3; 2], [Vec3; 2], f64, u32);
    /// How a face shows: its paint, and its picture by place.
    type Shows = (u8, fn(&Vec3) -> Vec2);

    fn flat_face(ps: &[Vec3], (paint, uv): Shows) -> Poly {
        let normal = unit(&newell(ps));
        Poly { corners: ps.iter().map(|p| Corner { pos: *p, uv: uv(p).map(fround), normal, extra: vec![0] }).collect(), attr: vec![paint] }
    }

    fn plain(p: &Vec3) -> Vec2 {
        [p[0] / 8.0, p[2] / 8.0]
    }

    /// A bevel cut in by hand: what the cut leaves of the faces, and all else that `strips` asks for.
    struct Hand {
        old: HullMesh,
        left: Vec<Poly>,
        g: Graph,
        t: Trimmed,
    }

    impl Hand {
        /// `picked` are the edges as links, and `strips` their stretches; `outlines` the points of each outline round the node at a place.
        fn new(old: &Arc<Mesh>, picked: &[[Vec3; 2]], left: Vec<Poly>, strips: &[Vec<Vec<Cross>>], outlines: &[(Vec3, Vec<(Vec3, Option<(usize, usize)>)>)]) -> Hand {
            let old = to_mesh(old);
            let mut mesh = to_mesh(&faces_from_corners(&left, "test").unwrap_or_else(|e| panic!("{}", e.message)));
            // The old places first, under their old numbers.
            let mut pos = old.pos.clone();
            let find = |pos: &[Vec3], p: &Vec3| pos.iter().position(|q| distance(p, q) < 1e-9).map(|i| i as u32);
            let ids: Vec<u32> = mesh.pos.iter().map(|p| find(&pos, p).unwrap_or(u32::MAX)).collect();
            let ids: Vec<u32> = ids.into_iter().zip(&mesh.pos).map(|(i, p)| if i < u32::MAX { i } else { pos.push(*p); pos.len() as u32 - 1 }).collect();
            mesh.tris.iter_mut().for_each(|t| t.v = t.v.map(|v| ids[v as usize]));
            mesh.pos = pos;
            let id = |p: &Vec3| find(&mesh.pos, p).unwrap_or_else(|| panic!("nothing at {p:?}"));
            let picked: Vec<[u32; 2]> = picked.iter().map(|e| e.each_ref().map(id)).collect();
            let g = graph_of(&old, &Around::of(&old), &picked);
            assert_eq!((g.links.len(), g.left.len()), (picked.len(), 0));
            let section = |(at, dirs, ft, segments): &Cross| Section { ids: at.each_ref().map(id), dirs: *dirs, ft: *ft, segments: *segments };
            let strips = strips.iter().map(|l| l.iter().map(|s| s.iter().map(section).collect()).collect()).collect();
            let node = |p: &Vec3| g.nodes.iter().position(|n| n.v == id(p)).unwrap();
            let outlines = outlines.iter().map(|(at, l)| (node(at), l.iter().map(|(p, strip)| Side { id: id(p), strip: *strip }).collect())).collect();
            Hand { old, left, t: Trimmed { mesh, strips, outlines }, g }
        }

        fn strips(&self, round: bool) -> Strips {
            strips(&self.old, &self.t, &self.g, &BevelOptionsResult { width: 0.5, segments: None, round, more: false }, "test").unwrap_or_else(|_| panic!("refused"))
        }

        /// The part with its strips in, and more faces; closed, but for old rims, and sound.
        fn whole(&self, s: &Strips, more: &[Poly]) -> Arc<Mesh> {
            let all = [&self.left, &s.polys, more].concat();
            let faces = faces_from_corners(&all, "test").unwrap_or_else(|e| panic!("{}", e.message));
            let f = face_faults(&faces);
            assert_eq!((f.t_junctions, f.degenerate, f.lit_behind, f.odd_edges, f.repeated), (0.0, 0.0, 0.0, 0.0, 0.0), "{:?}", f.points);
            faces
        }

        /// How much the bevel takes off a closed box of 4 ft.
        fn taken(&self, round: bool) -> f64 {
            let s = self.strips(round);
            let whole = self.whole(&s, &[]);
            assert_eq!(face_faults(&whole).open, 0.0);
            64.0 - signed_volume(&whole)
        }

        /// The ring round the node of an outline, from the strips' ends, with its leads, and its own mean direction.
        fn ring(&self, s: &Strips, outline: usize) -> (Vec<Corner>, Vec<Option<Vec3>>, Vec3) {
            let (mut ring, mut lead) = (vec![], vec![]);
            for side in &self.t.outlines[outline].1 {
                let (link, end) = side.strip.unwrap();
                let e = self.g.links[link].ends.map(|v| self.t.mesh.pos[v as usize]);
                let l = &s.ends[&(link, end)];
                assert_eq!(l[0].pos, self.t.mesh.pos[side.id as usize]);
                ring.extend_from_slice(&l[..l.len() - 1]);
                lead.resize(ring.len(), Some(unit(&sub(&e[end], &e[1 - end]))));
            }
            let n = ring.len();
            let up = (0..n).fold([0.0; 3], |s, i| {
                let (a, b) = (&ring[i], &ring[(i + 1) % n]);
                add_scaled(&s, &add(&a.normal, &b.normal), distance(&a.pos, &b.pos))
            });
            (ring, lead, unit(&up))
        }
    }

    /// Triangles, counterclockwise seen from outside.
    fn tris(polys: &[Poly]) -> Vec<Tri> {
        mesh_tris(&faces_from_corners(polys, "test").unwrap_or_else(|e| panic!("{}", e.message))).map(|[a, b, c]| [a, c, b]).collect()
    }

    /// Whether no two triangles go through each other, or touch where they share no corner.
    fn apart(l: &[Tri]) -> bool {
        let through = |a: &Tri, b: &Tri| (0..3).any(|k| edge_crossing(&a[k], &a[(k + 1) % 3], b).is_some());
        let shared = |a: &Tri, b: &Tri| a.iter().any(|p| b.iter().any(|q| same_point(p, q)));
        l.iter().enumerate().all(|(i, a)| l[..i].iter().all(|b| !through(a, b) && !through(b, a) && (shared(a, b) || !triangles_meet(a, b))))
    }

    /// The box of 4 ft with a band along its upper front edge, which is in pieces that meet at `joints`, every other one a link that runs
    /// back. `places` has the sections from left to right: how far along, how wide, in how many segments. The top is on the band's left. It
    /// is in parts that end at the places given with how each shows.
    fn on_box(joints: &[f64], places: &[(f64, f64, u32)], tops: &[(f64, Shows)], front: Shows) -> Hand {
        let on_edge = |x: f64| [x, 0.0, 4.0];
        let across = |(x, w, n): &(f64, f64, u32)| -> Cross { ([[*x, *w, 4.0], [*x, 0.0, 4.0 - w]], [[0.0, -1.0, 0.0], [0.0, 0.0, 1.0]], *w, *n) };
        let ends = |mut l: Vec<Vec3>| {
            // What the band leaves of the edge.
            let (first, last) = (places[0].0, places[places.len() - 1].0);
            if first > 0.0 { l.insert(0, on_edge(0.0)) }
            if last < 4.0 { l.push(on_edge(4.0)) }
            l
        };
        let (lefts, rights) = (ends(places.iter().map(|p| across(p).0[0]).collect()), ends(places.iter().map(|p| across(p).0[1]).collect()));
        let cap = |p: &(f64, f64, u32)| -> Vec<Vec3> {
            let (at, dirs, w, n) = across(p);
            if w > 0.0 { arc_section(&at[0], &dirs[0], &at[1], &dirs[1], f64::from(n), None).unwrap() } else { vec![at[0]] }
        };
        let whole = block([0.0; 3], [4.0; 3]);
        let mut left = vec![flat_face(&whole[0], (0, plain)), flat_face(&whole[4], (0, plain))];
        let mut from = 0.0;
        for (to, shows) in tops {
            let mut l: Vec<Vec3> = lefts.iter().copied().filter(|p| p[0] >= from && p[0] <= *to).collect();
            l.extend([[*to, 4.0, 4.0], [from, 4.0, 4.0]]);
            left.push(flat_face(&l, *shows));
            from = *to;
        }
        left[1].corners.splice(4.., []);
        if tops.len() > 1 {
            // The back has the corners between the top's parts too.
            let mut back = whole[4].clone();
            back.splice(3..3, tops[..tops.len() - 1].iter().rev().map(|t| [t.0, 4.0, 4.0]));
            left[1] = flat_face(&back, (0, plain));
        }
        let mut l = vec![[0.0; 3], [4.0, 0.0, 0.0]];
        l.extend(rights.iter().rev());
        left.push(flat_face(&l, front));
        let mut l = vec![[0.0, 4.0, 0.0], [0.0; 3]];
        l.extend(if places[0].0 > 0.0 { vec![on_edge(0.0)] } else { cap(&places[0]).into_iter().rev().collect() });
        l.push([0.0, 4.0, 4.0]);
        left.push(flat_face(&l, (0, plain)));
        let end = &places[places.len() - 1];
        let mut l = vec![[4.0, 0.0, 0.0], [4.0, 4.0, 0.0], [4.0; 3]];
        l.extend(if end.0 < 4.0 { vec![on_edge(4.0)] } else { cap(end) });
        left.push(flat_face(&l, (0, plain)));
        // The old box has the joints on its edge.
        let mut old = whole;
        old[1] = joints.iter().filter(|x| **x > 0.0 && **x < 4.0).map(|x| on_edge(*x)).collect();
        old[2] = [vec![[0.0; 3], [4.0, 0.0, 0.0], on_edge(4.0)], old[1].iter().rev().copied().collect(), vec![on_edge(0.0)]].concat();
        old[1] = [vec![on_edge(0.0)], old[1].clone(), vec![on_edge(4.0), [4.0; 3], [0.0, 4.0, 4.0]]].concat();
        let (mut picked, mut strips) = (vec![], vec![]);
        for (k, j) in joints.windows(2).enumerate() {
            let mut l: Vec<Cross> = places.iter().filter(|p| p.0 >= j[0] && p.0 <= j[1]).map(across).collect();
            if k % 2 == 1 {
                l.reverse();
                l.iter_mut().for_each(|c| (c.0, c.1) = ([c.0[1], c.0[0]], [c.1[1], c.1[0]]));
            }
            picked.push(if k % 2 == 1 { [on_edge(j[1]), on_edge(j[0])] } else { [on_edge(j[0]), on_edge(j[1])] });
            strips.push(vec![l]);
        }
        Hand::new(&solid(&old), &picked, left, &strips, &[])
    }

    fn simple(places: &[(f64, f64, u32)]) -> Hand {
        on_box(&[0.0, 4.0], places, &[(4.0, (0, plain))], (0, plain))
    }

    /// The corner that edges leave in the directions `edges`, counterclockwise seen from outside, with strips `w` ft wide that run out to
    /// points 20 ft on. Every other link comes to the corner. `wide` is the face with more than 180 degrees there, and `shows` how the faces
    /// show, each lying between an edge and the next.
    fn corner(edges: &[Vec3], wide: Option<usize>, w: f64, steps: &[u32], shows: &[Shows]) -> Hand {
        let e: Vec<Vec3> = edges.iter().map(unit).collect();
        let (n, far) = (e.len(), 20.0);
        let turn = |j: usize| if wide == Some(j) { -1.0 } else { 1.0 };
        // The face after edge j: its corner where the lines beside its edges cross, and the ways into it from both.
        let own = |j: usize| scale(&add(&e[j], &e[(j + 1) % n]), turn(j) * w / len(&cross(&e[j], &e[(j + 1) % n])));
        let into = |j: usize, from: usize, to: usize| scale(&unit(&square(&e[to], &e[from])), turn(j));
        let (after, before) = (|j: usize| into(j, j, (j + 1) % n), |j: usize| into(j, (j + 1) % n, j));
        let beside = |j: usize, way: Vec3| add_scaled(&scale(&e[j], far / 2.0), &way, w);
        let tip = |j: usize| scale(&e[j % n], far);
        let mut left = vec![];
        let (mut picked, mut strips, mut ring) = (vec![], vec![], vec![]);
        for j in 0..n {
            let (k, b) = ((j + 1) % n, (j + n - 1) % n);
            let mut l = vec![own(j), beside(j, after(j)), tip(j)];
            if wide == Some(j) {
                l.extend([scale(&add(&unit(&own(j)), &e[j]), far), scale(&unit(&own(j)), far), scale(&add(&unit(&own(j)), &e[k]), far)]);
            }
            l.extend([tip(k), beside(k, before(j))]);
            left.push(flat_face(&l, shows[j % shows.len()]));
            let dirs = [scale(&after(j), -1.0), scale(&before(b), -1.0)];
            let mut s: Vec<Cross> = vec![([own(j), own(b)], dirs, w, steps[j]), ([beside(j, after(j)), beside(j, before(b))], dirs, w, steps[j]), ([tip(j); 2], dirs, 0.0, 0)];
            if j % 2 == 1 {
                s.reverse();
                s.iter_mut().for_each(|c| (c.0, c.1) = ([c.0[1], c.0[0]], [c.1[1], c.1[0]]));
            }
            picked.push(if j % 2 == 1 { [tip(j), [0.0; 3]] } else { [[0.0; 3], tip(j)] });
            strips.push(vec![s]);
            ring.push((own(b), Some((j, j % 2))));
        }
        let old = |j: usize| {
            let mut l = vec![[0.0; 3], tip(j)];
            if wide == Some(j) {
                l.extend_from_slice(&left[j].corners[3..6].iter().map(|c| c.pos).collect::<Vec<Vec3>>());
            }
            l.push(tip(j + 1));
            l
        };
        Hand::new(&solid(&(0..n).map(old).collect::<Vec<_>>()), &picked, left, &strips, &[([0.0; 3], ring)])
    }

    /// The top rim of an upright of `n` sides, 3 ft from its middle to its corners and 2 ft high, beveled all round.
    fn round_rim(n: usize, w: f64, steps: u32) -> Hand {
        let half = std::f64::consts::PI / n as f64;
        let at = |r: f64, k: usize, z: f64| [r * cos(2.0 * half * k as f64), r * sin(2.0 * half * k as f64), z];
        let r = 3.0 - w / cos(half);
        let (mut old, mut left) = (vec![], vec![]);
        for (l, r, z) in [(&mut old, 3.0, 2.0), (&mut left, r, 2.0 - w)] {
            l.push((0..n).map(|k| at(3.0, n - 1 - k, 0.0)).collect::<Vec<Vec3>>());
            l.push((0..n).map(|k| at(r, k, 2.0)).collect());
            l.extend((0..n).map(|k| vec![at(3.0, k, 0.0), at(3.0, k + 1, 0.0), at(3.0, k + 1, z), at(3.0, k, z)]));
        }
        let picked: Vec<[Vec3; 2]> = (0..n).map(|k| [at(3.0, k, 2.0), at(3.0, k + 1, 2.0)]).collect();
        let strips: Vec<Vec<Vec<Cross>>> = (0..n)
            .map(|k| {
                let out = [cos(half * (2 * k + 1) as f64), sin(half * (2 * k + 1) as f64), 0.0];
                vec![[k, k + 1].iter().map(|k| ([at(r, *k, 2.0), at(3.0, *k, 2.0 - w)], [out, [0.0, 0.0, 1.0]], w, steps)).collect()]
            })
            .collect();
        // The last corner is the first one, as near as it is worked out: one place.
        let first = |p: Vec3| [0, 1, 2].map(|i| (p[i] * 1e9).round() / 1e9);
        let left = left.iter().map(|l| flat_face(&l.iter().map(|p| first(*p)).collect::<Vec<_>>(), (0, plain))).collect();
        let old: Vec<Vec<Vec3>> = old.iter().map(|l| l.iter().map(|p| first(*p)).collect()).collect();
        let strips: Vec<Vec<Vec<Cross>>> = strips.into_iter().map(|l| l.into_iter().map(|s: Vec<Cross>| s.into_iter().map(|c| (c.0.map(first), c.1, c.2, c.3)).collect()).collect()).collect();
        Hand::new(&solid(&old), &picked.iter().map(|e| e.map(first)).collect::<Vec<_>>(), left, &strips, &[])
    }

    #[test]
    fn a_strip_takes_what_its_section_cuts_off() {
        let chamfer = simple(&[(0.0, 0.5, 1), (4.0, 0.5, 1)]);
        let taken = chamfer.taken(false);
        assert!((taken - 0.5).abs() < 1e-6, "{taken}");
        let s = chamfer.strips(false);
        assert!(s.polys.len() == 1 && s.polys[0].corners.iter().all(|c| distance(&c.normal, &unit(&[0.0, -1.0, 1.0])) < 1e-9));
        let round = simple(&[(0.0, 0.5, 16), (4.0, 0.5, 16)]);
        let taken = round.taken(true);
        assert!((taken / 0.2146 - 1.0).abs() < 0.01, "{taken}");
        // Lit as the cylinder it is, and at its borders as the faces are.
        for c in round.strips(true).polys.iter().flat_map(|p| &p.corners) {
            let out = scale(&sub(&c.pos, &[c.pos[0], 0.5, 3.5]), 2.0);
            assert!(distance(&c.normal, &out) < 2e-3, "{:?} at {:?}", c.normal, c.pos);
        }
    }

    #[test]
    fn a_strip_runs_out_in_one_point_on_the_edge() {
        let h = on_box(&[0.0, 2.0], &[(0.0, 0.3, 5), (1.4, 0.3, 5), (2.0, 0.0, 0)], &[(4.0, (0, plain))], (0, plain));
        h.taken(true);
        let s = h.strips(true);
        let tip = |p: &Poly| p.corners.iter().filter(|c| c.pos == [2.0, 0.0, 4.0]).count();
        assert_eq!(s.polys.iter().map(tip).sum::<usize>(), 2);
        assert_eq!(s.ends.keys().collect::<Vec<_>>(), [&(0, 0)]);
        assert_eq!(face_faults(&faces_from_corners(&s.polys, "test").unwrap()).slivers, 0.0);
    }

    /// How many feet of line there are over which the light jumps, in a strip or between it and the top or the front of the box.
    fn jumps(h: &Hand, s: &Strips) -> f64 {
        let beside = h.left.iter().filter(|p| p.corners[0].normal[2] > 0.9 || p.corners[0].normal[1] < -0.9);
        let edges = |p: &Poly| (0..p.corners.len()).map(|k| [p.corners[k].clone(), p.corners[(k + 1) % p.corners.len()].clone()]).collect::<Vec<_>>();
        let (own, faces): (Vec<_>, Vec<_>) = (s.polys.iter().flat_map(edges).collect(), beside.flat_map(edges).collect());
        let over = |[a, b]: &[Corner; 2], l: &[[Corner; 2]]| {
            let jump = |[c, d]: &&[Corner; 2]| same_point(&a.pos, &d.pos) && same_point(&b.pos, &c.pos) && distance(&a.normal, &d.normal).max(distance(&b.normal, &c.normal)) > 1e-6;
            l.iter().filter(jump).count() as f64 * distance(&a.pos, &b.pos)
        };
        // An edge inside is met from both sides.
        own.iter().map(|e| over(e, &own) / 2.0 + over(e, &faces)).sum()
    }

    #[test]
    fn the_light_has_no_rays_where_a_strip_runs_out() {
        for w in [0.5, 0.2] {
            for n in 2..=8 {
                // To the right, and to the left.
                let to = on_box(&[0.0, 1.5 + 2.0 * w], &[(0.0, w, n), (1.5, w, n), (1.5 + 2.0 * w, 0.0, 0)], &[(4.0, (0, plain))], (0, plain));
                let from = on_box(&[1.0, 4.0], &[(1.0, 0.0, 0), (1.0 + 2.0 * w, w, n), (4.0, w, n)], &[(4.0, (0, plain))], (0, plain));
                for (h, tip) in [(to, 1.5 + 2.0 * w), (from, 1.0)] {
                    h.taken(true);
                    let s = h.strips(true);
                    // The corner before the point is lit halfway between the top and the front.
                    let before = |c: &&Corner| c.pos[1] > 1e-6 && c.pos[2] < 4.0 - 1e-6 && (c.pos[0] - tip).abs() < w;
                    let inner: Vec<&Corner> = s.polys.iter().flat_map(|p| &p.corners).filter(before).collect();
                    let half = unit(&[0.0, -1.0, 1.0]);
                    assert!(!inner.is_empty() && inner.iter().all(|c| dot(&c.normal, &half) > cos(10.0 * DEG)), "{w} ft in {n} segments: {:?}", inner.first().map(|c| c.normal));
                    // Only over the short edge that begins in the point: with a ray for every segment it was 13 widths at 5.
                    let jumps = jumps(&h, &s);
                    assert!(jumps < 0.75 * w, "{jumps} ft at {w} ft in {n} segments");
                    assert_eq!(face_faults(&faces_from_corners(&s.polys, "test").unwrap()).slivers, 0.0);
                }
            }
        }
        // Too narrow for a corner before the point.
        for (w, n) in [(0.05, 5), (0.03, 4), (0.02, 3)] {
            let h = on_box(&[0.0, 1.5 + 2.0 * w], &[(0.0, w, n), (1.5, w, n), (1.5 + 2.0 * w, 0.0, 0)], &[(4.0, (0, plain))], (0, plain));
            h.taken(true);
            assert_eq!(face_faults(&faces_from_corners(&h.strips(true).polys, "test").unwrap()).slivers, 0.0, "{w}");
        }
    }

    #[test]
    fn a_strip_too_fine_for_a_corner_before_its_point_has_none() {
        // The section over an edge that bends so far, and the point two widths on.
        let before = |bend: f64, w: f64, n: usize| {
            let ways = [[0.0, 1.0, 0.0], [0.0, -cos(bend * DEG), -sin(bend * DEG)]];
            let back = ways.each_ref().map(|d| scale(d, -1.0));
            let at = arc_section(&scale(&ways[0], w), &back[0], &scale(&ways[1], w), &back[1], n as f64, None).unwrap();
            let corner = |pos: &Vec3| Corner { pos: *pos, uv: [0.0; 2], normal: [0.0, 0.0, 1.0], extra: vec![0] };
            before_point(&corner(&[2.0 * w, 0.0, 0.0]), &at.iter().map(corner).collect::<Vec<_>>())
        };
        assert!(before(150.0, 0.05, 8).is_none());
        assert!(before(150.0, 0.5, 8).is_some() && before(90.0, 0.5, 5).is_some());
    }

    #[test]
    fn an_edge_in_twelve_pieces_has_one_even_strip() {
        let joints: Vec<f64> = (0..=12).map(|k| f64::from(k) / 3.0).collect();
        for (round, n) in [(true, 5), (false, 1)] {
            let places: Vec<(f64, f64, u32)> = joints.iter().map(|x| (*x, 0.5, n)).collect();
            let pieces = on_box(&joints, &places, &[(4.0, (0, plain))], (0, plain));
            let one = simple(&[(0.0, 0.5, n), (4.0, 0.5, n)]);
            assert!((pieces.taken(round) - one.taken(round)).abs() < 1e-6);
            let s = pieces.strips(round);
            assert_eq!(s.polys.len(), n as usize);
            // At the joints only the corners of the lines.
            let inside = |c: &Corner| c.pos[0] > 1e-6 && c.pos[0] < 4.0 - 1e-6 && c.pos[1] > 1e-6 && c.pos[2] < 4.0 - 1e-6;
            assert!(!s.polys.iter().flat_map(|p| &p.corners).any(inside));
            assert_eq!(s.ends.len(), 2);
        }
    }

    #[test]
    fn a_strip_changes_its_look_where_the_face_does() {
        let (one, two): (Shows, Shows) = ((1, |p| [p[0] / 8.0, p[1] / 8.0]), (2, |p| [p[1] / 4.0 + 0.3, 1.0 - p[0] / 4.0]));
        for n in [1, 5] {
            let h = on_box(&[0.0, 4.0], &[(0.0, 0.5, n), (1.7, 0.5, n), (4.0, 0.5, n)], &[(1.7, one), (4.0, two)], (3, plain));
            h.taken(n > 1);
            let s = h.strips(n > 1);
            for p in &s.polys {
                let ([from, to], shows) = if p.attr == [1] { ([0.0, 1.7], one.1) } else { ([1.7, 4.0], two.1) };
                assert!(p.attr != [3]);
                for c in &p.corners {
                    assert!(c.pos[0] > from - 1e-3 && c.pos[0] < to + 1e-3, "{:?} in {:?}", c.pos, p.attr);
                    // As on the top, were it laid flat as far as the arc is long.
                    let gone = if n > 1 { acos(((0.5 - c.pos[1]) * 2.0).clamp(-1.0, 1.0)) } else { 0.0 };
                    let gone = if n > 1 { (std::f64::consts::FRAC_PI_2 - gone) / 2.0 } else { (0.5 - c.pos[1]) * 2.0_f64.sqrt() };
                    let want = shows(&[c.pos[0], 0.5 - gone, 4.0]);
                    assert!((0..2).all(|k| (c.uv[k] - want[k]).abs() < 2e-3), "{:?} for {want:?} at {:?}", c.uv, c.pos);
                }
            }
            assert_eq!(s.polys.iter().filter(|p| p.attr == [1]).count(), n as usize);
            // Without a section there all of it has the look of its middle.
            let mut h = h;
            h.t.strips[0][0].remove(1);
            h.taken(n > 1);
            for p in &h.strips(n > 1).polys {
                assert!(p.attr == [2] && p.corners.iter().filter(|c| c.pos[2] == 4.0).all(|c| (c.uv[1] - 1.0 + c.pos[0] / 4.0).abs() < 1e-6));
            }
        }
    }

    #[test]
    fn segments_go_over_in_fewer() {
        let h = simple(&[(0.0, 0.5, 5), (2.0, 0.3, 3), (4.0, 0.1, 1)]);
        h.taken(true);
        let s = h.strips(true);
        assert_eq!(s.polys.len(), 8 + 4);
        assert_eq!(face_faults(&faces_from_corners(&s.polys, "test").unwrap()).slivers, 0.0);
    }

    #[test]
    fn the_picture_goes_on_at_its_size_and_never_jumps() {
        let top: Shows = (0, |p| [p[0] / 8.0, p[1] / 8.0]);
        let places = [(0.0, 0.5, 5), (1.0, 0.5, 5), (2.0, 0.25, 5), (3.0, 0.4, 5), (4.0, 0.4, 5)];
        let s = on_box(&[0.0, 4.0], &places, &[(4.0, top)], (0, |p| [p[0] / 8.0 + 0.5, p[2] / 8.0])).strips(true);
        let all: Vec<&Corner> = s.polys.iter().flat_map(|p| &p.corners).collect();
        assert_eq!(all.len(), 4 * 5 * 4);
        for a in &all {
            assert!(all.iter().all(|b| !same_point(&a.pos, &b.pos) || a.uv == b.uv), "a jump at {:?}", a.pos);
            assert!((a.uv[0] - a.pos[0] / 8.0).abs() < 1e-6);
        }
        for p in &s.polys {
            // The steps across the strip, at both ends.
            for (a, b) in (0..4).map(|k| (&p.corners[k], &p.corners[(k + 1) % 4])).filter(|(a, b)| a.pos[0] == b.pos[0]) {
                assert!((distance(&a.pos, &b.pos) - 8.0 * (a.uv[1] - b.uv[1]).abs()).abs() < 1e-5);
            }
        }
        // One picture laid flat over the edge: no seam on either side.
        let s = on_box(&[0.0, 4.0], &places, &[(4.0, top)], (0, |p| [p[0] / 8.0, (p[2] - 4.0) / 8.0])).strips(true);
        for c in s.polys.iter().flat_map(|p| &p.corners) {
            let want = if c.pos[2] == 4.0 { c.pos[1] } else if c.pos[1] == 0.0 { c.pos[2] - 4.0 } else { continue };
            assert!((c.uv[1] - want / 8.0).abs() < 1e-6, "{:?} at {:?}", c.uv, c.pos);
        }
    }

    #[test]
    fn a_strip_goes_all_the_way_round() {
        for (sides, steps) in [(4, 5), (12, 5), (40, 3)] {
            let h = round_rim(sides, 0.3, steps);
            let s = h.strips(true);
            assert_eq!(face_faults(&h.whole(&s, &[])).open, 0.0);
            assert_eq!((s.polys.len(), s.ends.len()), (sides * steps as usize, 0));
            // Lit evenly where it turns by less than 40 degrees.
            let all: Vec<&Corner> = s.polys.iter().flat_map(|p| &p.corners).collect();
            let inner = || all.iter().filter(|c| c.pos[2] < 2.0 - 1e-9 && c.pos[2] > 1.7 + 1e-9);
            let one = |a: &Corner| inner().filter(|b| same_point(&a.pos, &b.pos)).all(|b| distance(&a.normal, &b.normal) < 1e-9);
            assert_eq!(inner().all(|a| one(a)), sides > 4);
        }
    }

    #[test]
    fn a_strip_ends_in_the_plane_of_a_rim() {
        // The upright of an open box whose rim rises to the right and the back; and one whose rim falls, so that the strip ends before the
        // last piece of its edge.
        for (rise, joint) in [([0.25, 0.5], None), ([-0.4, -0.4], Some(3.9))] {
            let w = 0.4;
            let high = |x: f64, y: f64| 4.0 + x * rise[0] + y * rise[1];
            let (a, b, c, d) = ([0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]);
            let wall = |p: [f64; 2], q: [f64; 2]| vec![[p[0], p[1], 0.0], [q[0], q[1], 0.0], [q[0], q[1], high(q[0], q[1])], [p[0], p[1], high(p[0], p[1])]];
            let floor = |l: Vec<[f64; 2]>| l.into_iter().rev().map(|p| [p[0], p[1], 0.0]).collect::<Vec<Vec3>>();
            let mut old = [floor(vec![a, b, c, d]), wall(a, b), wall(b, c), wall(c, d), wall(d, a)];
            let on = |z: f64| [0.0, 0.0, z];
            let stops: Vec<f64> = [0.0].into_iter().chain(joint).chain([4.0]).collect();
            if let Some(z) = joint {
                old[1].push(on(z));
                old[4].insert(2, on(z));
            }
            let dirs = [[0.0, -1.0, 0.0], [-1.0, 0.0, 0.0]];
            let arc = arc_section(&[0.0, w, 0.0], &dirs[0], &[w, 0.0, 0.0], &dirs[1], 5.0, None).unwrap();
            let mut low: Vec<[f64; 2]> = arc.iter().map(|p| [p[0], p[1]]).collect();
            low.extend([b, c, d]);
            let left = [floor(low), wall([w, 0.0], b), wall(b, c), wall(c, d), wall(d, [0.0, w])].iter().map(|l| flat_face(l, (0, plain))).collect();
            let section = |z: [f64; 2]| -> Cross { ([[0.0, w, z[0]], [w, 0.0, z[1]]], dirs, w, 5) };
            let mut strips = vec![vec![vec![section([0.0; 2]), section([high(0.0, w), high(w, 0.0)])]]];
            strips.resize(stops.len() - 1, vec![]);
            let picked: Vec<[Vec3; 2]> = stops.windows(2).map(|z| [on(z[0]), on(z[1])]).collect();
            let h = Hand::new(&solid(&old), &picked, left, &strips, &[]);
            let s = h.strips(true);
            // Four sides of the old rim and the five of the strip's end.
            assert_eq!(face_faults(&h.whole(&s, &[])).open, 9.0);
            let end = &s.ends[&(0, 1)];
            assert!(end.len() == 6 && end.iter().all(|c| (c.pos[2] - high(c.pos[0], c.pos[1])).abs() < 1e-9), "{joint:?}");
        }
    }

    #[test]
    fn a_strip_is_lit_as_its_faces_are_where_it_meets_them() {
        // The top's light leans this far to the back.
        for (deg, on_line, on_ring) in [(10.0_f64, true, true), (30.0, true, false), (50.0, false, false)] {
            let mut h = simple(&[(0.0, 0.5, 5), (4.0, 0.5, 5)]);
            let leaning = [0.0, sin(deg.to_radians()), cos(deg.to_radians())];
            let up = |c: &Corner| c.normal == [0.0, 0.0, 1.0];
            h.t.mesh.tris.iter_mut().flat_map(|t| &mut t.c).filter(|c| up(c)).for_each(|c| c.normal = leaning);
            let s = h.strips(true);
            let want = |leans: bool| if leans { leaning } else { [0.0, 0.0, 1.0] };
            let same = |c: &Corner, n: Vec3| distance(&c.normal, &n) < 1e-9;
            let line: Vec<&Corner> = s.polys.iter().flat_map(|p| &p.corners).filter(|c| c.pos[2] == 4.0).collect();
            assert!(line.len() == 2 && line.iter().all(|c| same(c, want(on_line))), "{deg}");
            // The ring takes it from the right line to the left at the edge's beginning.
            assert!(same(&s.ends[&(0, 0)][5], want(on_ring)) && same(&s.ends[&(0, 1)][0], want(on_ring)), "{deg}");
        }
    }

    #[test]
    fn a_trailers_second_picture_is_carried_on_too() {
        let mut h = on_box(&[0.0, 4.0], &[(0.0, 0.5, 5), (4.0, 0.5, 5)], &[(4.0, BOX_SHOWS[0])], BOX_SHOWS[2]);
        for c in h.t.mesh.tris.iter_mut().flat_map(|t| &mut t.c).filter(|c| c.normal == [0.0, 0.0, 1.0]) {
            c.extra = [vec![0x02], (c.uv[0] as f32).to_be_bytes().to_vec(), (c.uv[1] as f32).to_be_bytes().to_vec()].concat();
        }
        let s = h.strips(true);
        for c in s.polys.iter().flat_map(|p| &p.corners) {
            let second = second_uv(&c.extra).unwrap();
            assert!(c.extra.len() == 9 && (0..2).all(|k| (second[k] - c.uv[k]).abs() < 1e-6), "{second:?} for {:?}", c.uv);
        }
    }

    /// A box's corner in the origin, and the pictures of its faces: the top, the right one and the back.
    const BOX: [Vec3; 3] = [[-1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]];
    const BOX_SHOWS: [Shows; 3] = [(0, |p| [p[0] / 8.0, p[1] / 8.0]), (0, |p| [p[1] / 8.0 + 0.3, p[2] / 8.0]), (0, |p| [p[0] / 8.0 + 0.6, p[2] / 8.0])];

    #[test]
    fn a_boxs_corner_shares_the_strips_ends() {
        let h = corner(&BOX, None, 0.5, &[5; 3], &BOX_SHOWS);
        let s = h.strips(true);
        let (ring, lead, up) = h.ring(&s, 0);
        assert_eq!(ring.len(), 15);
        // All on the ball, with its normals.
        assert!(ring.iter().all(|c| distance(&c.pos, &add_scaled(&[-0.5; 3], &c.normal, 0.5)) < 1e-3));
        // Laid in one look the ring keeps the places of the strip that has it, and is one picture.
        let at = h.t.outlines[0].1[0].strip.unwrap();
        let look = &s.looks[&at];
        // Both strips on the top's edges show the top, the third another face.
        assert_eq!(h.t.outlines[0].1.iter().map(|side| look.is(&s.looks[&side.strip.unwrap()])).collect::<Vec<_>>(), [true, true, false]);
        let ring: Vec<Corner> = ring.iter().map(|c| look.laid(c)).collect();
        for (c, d) in ring.iter().zip(&s.ends[&at]).take(6) {
            assert!((0..2).all(|k| (c.uv[k] - d.uv[k]).abs() < 1e-3), "{:?} for {:?}", c.uv, d.uv);
        }
        let (polys, how) = close(&ring, &lead, &up, true, &look.attr, "test").unwrap_or_else(|_| panic!("refused"));
        assert_eq!((how, polys.len()), (Closed::Round, 25));
        // Open only where the three faces were.
        assert_eq!(face_faults(&h.whole(&s, &polys)).open, 3.0);
        // Where one picture lies flat over all three faces the ring is in one as it is.
        let h = corner(&BOX, None, 0.5, &[5; 3], &[(0, |p| [(p[0] - p[2]) / 8.0, (p[1] - p[2]) / 8.0])]);
        let s = h.strips(true);
        let ends: Vec<&Vec<Corner>> = h.t.outlines[0].1.iter().map(|side| &s.ends[&side.strip.unwrap()]).collect();
        assert!((0..3).all(|k| (0..2).all(|j| (ends[k][5].uv[j] - ends[(k + 1) % 3][0].uv[j]).abs() < 1e-6)));
    }

    /// The strips of a corner, with the ring of their ends closed: how, or None where it isn't, and all their triangles.
    fn closed(h: &Hand) -> (Option<Closed>, Vec<Tri>) {
        let s = h.strips(true);
        let (ring, lead, up) = h.ring(&s, 0);
        match close(&ring, &lead, &up, true, &[0], "test") {
            Ok((polys, how)) => (Some(how), tris(&[s.polys, polys].concat())),
            Err(_) => (None, tris(&s.polys)),
        }
    }

    #[test]
    fn the_strips_at_the_foot_of_a_wedge_keep_clear_of_each_other() {
        // An upright wedge on a deck: its front edge, straight up or leaning, and both edges at its foot.
        for between in [20.0_f64, 40.0, 60.0, 90.0] {
            for lean in [-0.5, 0.0, 0.5] {
                let half = (between / 2.0).to_radians();
                let h = corner(&[[lean, 0.0, 1.0], [cos(half), sin(half), 0.0], [cos(half), -sin(half), 0.0]], Some(1), 0.25, &[5; 3], &[(0, plain)]);
                let (how, all) = closed(&h);
                assert!(matches!(how, Some(Closed::Round | Closed::Dome)), "{between} degrees, leaning {lean}: {how:?}");
                assert!(apart(&all), "{between} degrees, leaning {lean}");
            }
        }
    }

    #[test]
    fn nearly_every_corners_strips_leave_a_ring_that_closes() {
        // The random corners of corners.rs, with those whose strips would run through each other.
        let mut seed = 12345_u32;
        let mut any = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from(seed) / 4_294_967_296.0
        };
        let (mut made, mut refused) = ([0; 3], 0);
        while made.iter().sum::<usize>() + refused < 300 {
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
            let between: Vec<f64> = (0..n).map(|j| acos(dot(&edges[j], &edges[next(j)])).to_degrees()).collect();
            if (0..n).any(|j| between[j] < 15.0 || between[j] > 160.0 || (round[next(j)] - round[j] + 360.0) % 360.0 > 171.0) {
                continue;
            }
            let normals: Vec<Vec3> = (0..n).map(|j| unit(&cross(&edges[j], &edges[next(j)]))).collect();
            let bends: Vec<f64> = (0..n).map(|j| acos(dot(&normals[(j + n - 1) % n], &normals[j])).to_degrees()).collect();
            if bends.iter().any(|b| *b < 5.0 || *b > 175.0) {
                continue;
            }
            let steps = |bend: &f64| {
                let long = w / tan((bend / 2.0).to_radians()) * bend.to_radians();
                ((bend / 20.0).ceil() as u32).min((long / SNAP_FT) as u32).max(1)
            };
            let (how, _) = closed(&corner(&edges, None, w, &bends.iter().map(steps).collect::<Vec<u32>>(), &[(0, plain)]));
            match how {
                Some(how) => made[how as usize] += 1,
                None => {
                    refused += 1;
                    // Only where an edge as sharp as a blade stands beside a narrow face.
                    let (sharpest, narrowest) = (bends.iter().fold(0.0, |m, b| b.max(m)), between.iter().fold(180.0, |m, b| b.min(m)));
                    assert!(sharpest > 120.0 && narrowest < 40.0, "{bends:?} {between:?}");
                }
            }
        }
        assert!(refused < 15 && made[0] > 200, "{made:?}, {refused} refused");
    }

    #[test]
    fn sections_that_belong_to_no_line_are_refused() {
        // The left line's end isn't on the band.
        let mut h = simple(&[(0.0, 0.5, 5), (4.0, 0.5, 5)]);
        let back = h.t.mesh.pos.iter().position(|p| *p == [4.0; 3]).unwrap() as u32;
        h.t.strips[0][0][1].ids[0] = back;
        assert!(strips(&h.old, &h.t, &h.g, &BevelOptionsResult { width: 0.5, segments: None, round: true, more: false }, "test").is_err());
    }
}
