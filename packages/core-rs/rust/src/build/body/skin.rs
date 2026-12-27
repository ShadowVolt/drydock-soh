// SPDX-License-Identifier: MIT
//! The faces the game gets for a body: its areas divided as finely as their lines bend, with the normals of the true curve.
//!
//! - **It is asked of a body or of one that is placed,** and is in the ship either way. The numbers `u`, `v` of a place are those of the placed body's areas, whose
//!   rings go round counterclockwise from outside; so `went.rs` and `spot_on` take the places of `net::placed`.
//! - **A line's steps** are as many as its bend asks for, one for 15 degrees, and as keep long straight pieces near the curve: one that is
//!   longer than an eighth of the body's size is off by no more than a thousandth of it, 3 cm on a hull 30 m long, about a pixel where all of it fills the view
//!   (`size_of`). Shorter ones may bend by the 15 degrees, so a cylinder has 24 sides. They are rounded up to one of `COUNTS`, so that lines of about the same bend have the same.
//! - **A line's steps are its own.** What bends elsewhere on the body doesn't change them, so a point that is pulled leaves the skin alone where no line changed. Only a
//!   count that was typed is also the least for the lines across from it in the two areas beside.
//! - **A flat area is one face,** whatever its outline. Across a one-way area there is one step. Where two sides across from each other have different steps, the row
//!   beside the coarser one is parted into triangles, so no side has a point that its neighbor hasn't.
//! - **A stored face has three or four corners,** and four only when they are flat: the runner would part another (model/faces_kept.rs), and `of` would no longer
//!   fit. The two triangles of four bent corners are one face to the user, as they are in a form.
//! - **Which way two triangles part** is by the shorter diagonal, of two alike by the one at the lowest id, and the other way when `turned`. So it doesn't hang on
//!   where a ring begins, and both halves of a body part alike.
//! - **The normals** are the surface's own. Along a soft line both sides have the line's, at a point the mean of the areas between two hard lines, or of the flat and
//!   the one-way ones among them, as these decide along the lines too. Where a hard line is at the point, areas that meet there at more than 40 degrees have each their own, and an edge
//!   fades out along the soft line it runs on into (`apart`). One that would light a triangle from behind is the triangle's own instead. So are those of four bent corners
//!   between straight lines whose two triangles fold at more than 40 degrees, but along soft lines only those that are as far off it.
//! - **The texture** runs on over soft lines from one bent area to the next by the lengths of their sides, a tile as large as on every new part, upright on the first of
//!   them; a flat area has its own. It is what a new body looks like: one that was changed takes its old one along (make.rs).
//! - **The same body gives the same bytes:** nothing goes by the order of a HashMap.

use super::curve::{at as place_on, bend};
use super::net::{placed, Net};
use super::patch::{fade, on_rim, AreaKind, Own, Patch, Spot, Surfaces};
use crate::build::cdt::triangulate;
use crate::build::fresh_look::{laid_polygon, TILE_FT};
use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::{center, inside2, plane_axes};
use crate::build::shapes::is_good_quad;
use crate::companion::body::{BodyArea, BodyDrawing, BodyLine};
use crate::format::errors::SohError;
use crate::geometry::normals::fallback_min_dot;
use crate::geometry::rasterise::tri_collapsed;
use crate::interior::surfaces::texture_axes;
use crate::js::jsmath::hypot2;
use crate::js::jsnum::fround;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::index::QuickMap;
use crate::vec3::{add, add_scaled, box_of, cross, distance, dot, length, lerp, newell, sub, unit_recip_or_zero as unit, Vec2, Vec3};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;

/// A curve gets a step for each of these, in radians: 7.5 degrees. At twice that one sees corners in the outline of a nose.
const STEP: f64 = std::f64::consts::PI / 24.0;
/// How far a straight piece of a line may be off its curve, as a share of the body's size, unless it is shorter than the second share.
const OFF: f64 = 5e-4;
const SHORT: f64 = 0.125;
/// The counts a line gets by itself. Each is part of a later one, so that rows beside each other mostly have the same places or every second one.
const COUNTS: [usize; 12] = [1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64];
/// Where in an area its middle is asked how much it bends, as shares of the way from one side to the other.
const WITHIN: [f64; 3] = [0.25, 0.5, 0.75];
/// cos 40°: two areas that meet at more than this where an edge ends are lit each for itself there.
const FADES: f64 = 0.766_044_443_118_978;
/// No step is shorter than this, about a millimeter, whatever a line bends or is told.
const LEAST_STEP_FT: f64 = 0.003;
/// Two shares of a side that are nearer than this are one.
const SAME: f64 = 1e-9;

/// Where a stored face of the skin lies on its area.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FaceOf {
    pub area: u32,
    /// For each of its corners counterclockwise from outside, the last twice for a triangle: a stored triangle's mesh corners are 0, 2, 1 of them, a stored quad's 0, 3, 2, 2, 1, 0.
    /// On an area without four sides, which is flat, the place in its plane: feet from its first point, the first number along its first line. At the tip of a
    /// cone's side, where all `u` are one place, the `u` in the middle of the face.
    pub uv: [[f64; 2]; 4],
}

pub struct Skin {
    pub faces: Arc<Mesh>,
    /// One for each stored face.
    pub of: Vec<FaceOf>,
    /// Each line as it is drawn, from its first end to its second, in the record's order.
    pub lines: Vec<(u32, Vec<Vec3>)>,
}

/// The skin of a body, before anything is cut from it.
pub fn skin(b: &BodyDrawing) -> Result<Skin, SohError> {
    let here = placed(b)?;
    let net = Net::of(&here)?;
    let all = Surfaces::of(&net);
    let same = LAST.with(|last| last.borrow_mut().take()).map_or_else(Vec::new, |k| k.still(&all));
    same.into_iter().for_each(|(area, p)| all.take(area, p));
    let lines = divided(&all);
    let place = here.lines.iter().enumerate().map(|(i, l)| (l.id, i)).collect();
    let mut out = Making { all: &all, lines, place, points: QuickMap::default(), tiles: QuickMap::default(), mesh: MeshBuilder::new(here.areas.len() * 8, here.areas.len() * 4), of: vec![] };
    out.tiles = out.unrolled();
    for a in &here.areas {
        out.area(a.id, a.turned)?;
    }
    LAST.with(|last| *last.borrow_mut() = Some(Kept::of(&all)));
    let lines = here.lines.iter().zip(out.lines).map(|(l, d)| (l.id, d.at)).collect();
    Ok(Skin { faces: out.mesh.finish(None), of: out.of, lines })
}

/// A place on the skin by its area and its two numbers, as `FaceOf` has them. On the true surface, not on a face of it. Whoever asks for more than one place on an
/// area takes `Surface`.
pub fn spot_on(net: &Net, area: u32, uv: [f64; 2]) -> Result<Spot, SohError> {
    Ok(Surface::of(net, area)?.spot(uv))
}

/// Whether two triangles over four corners part from corner 0 to 2, and not from 1 to 3: along the shorter diagonal, and where the two are alike to a billionth, along
/// the one that ends at the lowest id.
pub fn short_way(at: &[Vec3; 4], ids: &[u32; 4]) -> bool {
    let (a, b) = (distance(&at[0], &at[2]), distance(&at[1], &at[3]));
    if (a - b).abs() <= 1e-9 * a.max(b) { ids[0].min(ids[2]) < ids[1].min(ids[3]) } else { a < b }
}

// ------------------------------------------------------------------ kept from one skin to the next

/// A line as the last skin had it, with all that a patch goes by.
struct KeptLine {
    ends: [u32; 2],
    hard: bool,
    curve: [Vec3; 4],
    on: [Option<u32>; 2],
    beside: Vec<u32>,
}

/// The patches of the last skin that was made. The page makes one every frame of a drag, and most of its areas are as they were.
struct Kept {
    frame: [Vec3; 4],
    lines: QuickMap<u32, KeptLine>,
    areas: QuickMap<u32, (BodyArea, Rc<Patch>)>,
}

thread_local! {
    static LAST: RefCell<Option<Kept>> = const { RefCell::new(None) };
}

fn same_bits<const N: usize>(a: &[Vec3; N], b: &[Vec3; N]) -> bool {
    a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| a.to_bits() == b.to_bits())
}

impl Kept {
    fn of(all: &Surfaces) -> Kept {
        let net = all.net;
        let line = |l: &BodyLine| KeptLine { ends: l.ends, hard: net.is_hard(l.id), curve: all.made(l), on: l.ends.map(|p| net.runs_on(l.id, p)), beside: net.beside(l.id).to_vec() };
        Kept {
            frame: all.frame(),
            lines: net.body.lines.iter().map(|l| (l.id, line(l))).collect(),
            areas: net.body.areas.iter().filter_map(|a| Some((a.id, (a.clone(), all.patch(a.id)?)))).collect(),
        }
    }

    /// The patches that are the same in another net, to the bit. A patch goes by the curves of its own lines and by those of the areas across its soft ones
    /// (`Surfaces::line_faces`), by where they run on and by what they part, and by nothing else.
    fn still(self, all: &Surfaces) -> Vec<(u32, Rc<Patch>)> {
        if !same_bits(&self.frame, &all.frame()) {
            return vec![];
        }
        let net = all.net;
        let same = |l: &BodyLine| {
            self.lines.get(&l.id).is_some_and(|k| {
                k.ends == l.ends && k.hard == net.is_hard(l.id) && same_bits(&k.curve, &all.made(l)) && k.beside == net.beside(l.id) && k.on == l.ends.map(|p| net.runs_on(l.id, p))
            })
        };
        let lines: QuickMap<u32, bool> = net.body.lines.iter().map(|l| (l.id, same(l))).collect();
        let whole: QuickMap<u32, bool> = net
            .body
            .areas
            .iter()
            .map(|a| (a.id, self.areas.get(&a.id).is_none_or(|k| k.0 == *a) && net.lines_of(a.id).iter().all(|l| lines.get(l) == Some(&true))))
            .collect();
        let holds = |a: u32| whole.get(&a) == Some(&true) && net.lines_of(a).iter().filter(|l| !net.is_hard(**l)).flat_map(|l| net.beside(*l)).all(|b| whole.get(b) == Some(&true));
        net.body.areas.iter().filter(|a| holds(a.id)).filter_map(|a| self.areas.get(&a.id).map(|k| (a.id, k.1.clone()))).collect()
    }
}

// ------------------------------------------------------------------ one area, to ask for places on

/// The true surface of an area, in the body's coordinates.
pub struct Surface {
    own: Rc<Own>,
    kind: AreaKind,
    /// None for one without four sides, which has the plane.
    patch: Option<Rc<Patch>>,
    /// In the body's coordinates: the way it faces as a whole.
    normal: Vec3,
    /// Its first point and the two ways of its plane.
    plane: [Vec3; 3],
    /// From where the curves are made to the body's coordinates: where the origin goes, and the three ways.
    out: [Vec3; 4],
}

impl Surface {
    pub fn of(net: &Net, area: u32) -> Result<Surface, SohError> {
        Surfaces::of(net).one(area)
    }

    /// Its two numbers are those of `FaceOf`. A little under 0 or over 1 it goes on as it was going.
    pub fn spot(&self, [u, v]: [f64; 2]) -> Spot {
        let Some(patch) = &self.patch else {
            return Spot { at: add_scaled(&add_scaled(&self.plane[0], &self.plane[1], u), &self.plane[2], v), normal: self.normal };
        };
        let at = self.placed(&self.own.reach(patch, u, v)[0]);
        let normal = if self.kind == AreaKind::Flat { self.normal } else { self.square(&self.own.faces(patch, [u, v])) };
        Spot { at, normal }
    }

    fn placed(&self, p: &Vec3) -> Vec3 {
        let [o, x, y, z] = &self.out;
        std::array::from_fn(|k| p[0] * x[k] + p[1] * y[k] + p[2] * z[k] + o[k])
    }

    /// A way square to the surface where the curves are made, square to it here.
    fn square(&self, n: &Vec3) -> Vec3 {
        square(&self.out, n)
    }

    /// The two numbers of a place in the plane of an area without four sides.
    fn in_plane(&self, p: &Vec3) -> [f64; 2] {
        let d = sub(p, &self.plane[0]);
        [dot(&d, &self.plane[1]), dot(&d, &self.plane[2])]
    }
}

fn square([_, x, y, z]: &[Vec3; 4], n: &Vec3) -> Vec3 {
    let (a, b, c) = (cross(y, z), cross(z, x), cross(x, y));
    unit(&std::array::from_fn(|k| a[k] * n[0] + b[k] * n[1] + c[k] * n[2]))
}

impl Surfaces<'_, '_> {
    /// From where the curves are made to the body's coordinates: where the origin goes, and the three ways.
    fn frame(&self) -> [Vec3; 4] {
        let way = |k: usize| self.net.out_way(&std::array::from_fn(|i| if i == k { 1.0 } else { 0.0 }));
        [self.net.out(&[0.0; 3]), way(0), way(1), way(2)]
    }

    /// One area to ask for places on.
    pub fn one(&self, area: u32) -> Result<Surface, SohError> {
        let Some(a) = self.net.area(area) else { return Err(SohError::new(format!("there is no face {area}"))) };
        let (own, out) = (self.own(area), self.frame());
        let normal = square(&out, &own.normal);
        let from = self.net.at(a.ring[0]);
        let on = sub(&self.net.at(a.ring[1]), &from);
        let x = unit(&add_scaled(&on, &normal, -dot(&on, &normal)));
        Ok(Surface { kind: self.kind(area), patch: self.patch(area), normal, plane: [from, x, cross(&normal, &x)], own, out })
    }
}

// ------------------------------------------------------------------ the lines, divided

/// A line as the skin has it.
struct Divided {
    /// The places from its first end to its second.
    at: Vec<Vec3>,
    /// Which way the skin faces at each of them, on a soft line; its two ends are the points' own (`Making::point`). Empty for a hard one.
    faces: Vec<Vec3>,
    /// Whether an edge fades out into it from its first end, and from its second (`apart`).
    fades: [bool; 2],
}

/// Whether two areas meet at an angle at a point where a hard line ends, so that they are lit each for itself there: the lines at such a point needn't lie in one plane.
fn apart(all: &Surfaces, point: u32, a: u32, b: u32) -> bool {
    all.net.lines_at(point).iter().any(|l| all.net.is_hard(*l)) && dot(&all.own(a).faces_at(point), &all.own(b).faces_at(point)) < FADES
}

/// The size of a body, from corner to corner of the box round its points, for how finely its lines are divided. It goes by steps of √2, so that a hull that grows a little
/// keeps its pieces. It is reckoned where the curves are made, as the pieces are: a part that is moved, turned or scaled whole is divided as it was.
fn size_of(all: &Surfaces) -> f64 {
    let made: Vec<Vec3> = all.net.body.points.iter().map(|p| all.net.made_at(p.id)).collect();
    let size = box_of(&made).map_or(1.0, |b| distance(&b.min, &b.max));
    let mut whole: f64 = 1.0;
    while whole * std::f64::consts::SQRT_2 <= size {
        whole *= std::f64::consts::SQRT_2;
    }
    while whole > size && whole > 1e-6 {
        whole /= std::f64::consts::SQRT_2;
    }
    whole
}

/// The steps that a curve asks for on a body of a size.
fn asked(c: &[Vec3; 4], size: f64) -> usize {
    let along = unit(&sub(&c[3], &c[0]));
    // A piece of an `n`th is off by an eighth of the curve's second derivative over n²; what runs along the chord changes the pace and not the line.
    let second = |a: &Vec3, b: &Vec3, c: &Vec3| {
        let d = sub(&add(a, c), &add(b, b));
        6.0 * length(&add_scaled(&d, &along, -dot(&d, &along)))
    };
    let most = second(&c[0], &c[1], &c[2]).max(second(&c[1], &c[2], &c[3]));
    let near = (most / 8.0 / (size * OFF)).sqrt().min(distance(&c[0], &c[3]) / (size * SHORT));
    let n = (bend(c) / STEP).max(near) - 1e-6;
    count(n)
}

/// The first of the counts that is enough.
fn count(n: f64) -> usize {
    COUNTS.into_iter().find(|k| *k as f64 >= n).unwrap_or(COUNTS[COUNTS.len() - 1])
}

/// How many steps each line gets, in the record's order.
fn steps(all: &Surfaces) -> Vec<usize> {
    let b = all.net.body;
    let size = size_of(all);
    let curves: Vec<[Vec3; 4]> = b.lines.iter().map(|l| all.made(l)).collect();
    let mut out: Vec<usize> = b.lines.iter().zip(&curves).map(|(l, c)| l.steps.map_or_else(|| asked(c, size), usize::from)).collect();
    let place: QuickMap<u32, usize> = b.lines.iter().enumerate().map(|(i, l)| (l.id, i)).collect();
    // An area may bend more in its middle than on its rim: where an edge fades out, a straight line lies beside a bulge. Its lines get the steps that the middle asks for.
    for a in b.areas.iter().filter(|a| all.kind(a.id) == AreaKind::Smooth) {
        let (x, Some(p)) = (all.own(a.id), all.patch(a.id)) else { continue };
        for k in 0..2 {
            let most = WITHIN.into_iter().map(|t| asked(&p.along(k == 0, t), size)).max().unwrap_or(1);
            for side in [&x.sides[k], &x.sides[k + 2]] {
                for (i, l) in side.lines.iter().enumerate() {
                    let Some(at) = place.get(l).copied().filter(|at| b.lines[*at].steps.is_none()) else { continue };
                    out[at] = out[at].max(count(most as f64 * (side.shares[i + 1] - side.shares[i]) - 1e-6));
                }
            }
        }
    }
    if b.lines.iter().any(|l| l.steps.is_some()) {
        for a in b.areas.iter().filter(|a| all.kind(a.id) != AreaKind::Flat) {
            let x = all.own(a.id);
            if x.plain.is_none() {
                continue;
            }
            for k in 0..2 {
                let ([p], [q]) = (&x.sides[k].lines[..], &x.sides[k + 2].lines[..]) else { continue };
                // Of a one-way area the two straight sides have nothing to share.
                if all.kind(a.id) == AreaKind::OneWay && x.sides[k].straight && x.sides[k + 2].straight {
                    continue;
                }
                for (from, to) in [(place[p], place[q]), (place[q], place[p])] {
                    if let (Some(n), None) = (b.lines[from].steps, b.lines[to].steps) {
                        out[to] = out[to].max(usize::from(n));
                    }
                }
            }
        }
    }
    out.into_iter().zip(&curves).map(|(n, c)| n.min((distance(&c[0], &c[3]) / LEAST_STEP_FT) as usize).max(1)).collect()
}

fn divided(all: &Surfaces) -> Vec<Divided> {
    let lines = &all.net.body.lines;
    let curves: Vec<[Vec3; 4]> = lines.iter().map(|l| all.curve(l.id, l.ends[0])).collect();
    let frame = all.frame();
    lines
        .iter()
        .zip(&curves)
        .zip(steps(all))
        .map(|((l, c), n)| {
            let share = |i: usize| i as f64 / n as f64;
            let at = (0..=n).map(|i| if i == 0 { c[0] } else if i == n { c[3] } else { place_on(c, share(i)) }).collect();
            let faces = if all.net.is_hard(l.id) { vec![] } else { (0..=n).map(|i| if i == 0 || i == n { [0.0; 3] } else { square(&frame, &all.line_faces(l, share(i))) }).collect() };
            let fades = match all.net.beside(l.id) {
                [a, b] if !faces.is_empty() => l.ends.map(|p| apart(all, p, *a, *b)),
                _ => [false; 2],
            };
            Divided { at, faces, fades }
        })
        .collect()
}

// ------------------------------------------------------------------ the areas, cut

/// A corner of a face that is being made.
#[derive(Clone, Copy)]
struct Corner {
    at: Vec3,
    normal: Vec3,
    uv: [f64; 2],
    /// The point it is, or `NO_POINT`.
    id: u32,
}

const NO_POINT: u32 = u32::MAX;

/// A row of corners by their numbers, with the share of its side that each has.
#[derive(Clone)]
struct Row {
    of: Vec<usize>,
    share: Vec<f64>,
}

impl Row {
    fn back(&self) -> Row {
        Row { of: self.of.iter().rev().copied().collect(), share: self.share.iter().rev().map(|s| 1.0 - s).collect() }
    }

    fn steps(&self) -> usize {
        self.of.len() - 1
    }

    fn as_even(&self, shares: &[f64]) -> bool {
        self.share.len() == shares.len() && self.share.iter().zip(shares).all(|(a, b)| (a - b).abs() < SAME)
    }
}

/// Three or four corners counterclockwise, the first of them the one nearest to corner `from` of the area.
struct Cell {
    of: Vec<usize>,
    from: usize,
}

#[derive(Default)]
struct Cells(Vec<Cell>);

impl Cells {
    /// A corner named twice in a row counts once, and what has fewer than three is nothing.
    fn put(&mut self, of: &[usize], from: usize) {
        let mut of = of.to_vec();
        of.dedup();
        if of.len() > 1 && of.first() == of.last() {
            of.pop();
        }
        if of.len() > 2 {
            self.0.push(Cell { of, from: from % 4 });
        }
    }

    /// What lies between two rows that run the same way, `high` to the left of `low`: four corners where both go on to one share, else triangles, each on the row
    /// whose next place is nearer to where the other row is.
    fn between(&mut self, low: &Row, high: &Row, from: usize) {
        let (mut i, mut j) = (0, 0);
        while i < low.steps() || j < high.steps() {
            let (a, b) = (low.of[i], high.of[j]);
            let (on, up) = (low.share.get(i + 1).copied(), high.share.get(j + 1).copied());
            let far = |next: Option<f64>, other: f64| next.map_or(f64::INFINITY, |s| (s - other).abs());
            if on.zip(up).is_some_and(|(on, up)| (on - up).abs() < SAME) {
                self.put(&[a, low.of[i + 1], high.of[j + 1], b], from);
                (i, j) = (i + 1, j + 1);
            } else if far(on, high.share[j]) <= far(up, low.share[i]) + SAME {
                self.put(&[a, low.of[i + 1], b], from);
                i += 1;
            } else {
                self.put(&[a, high.of[j + 1], b], from);
                j += 1;
            }
        }
    }

    /// The same cell with a row of places in place of its edge from the row's first corner to its last.
    fn along(&mut self, cell: &Cell, edge: &Row, from: usize) {
        let n = cell.of.len();
        let last = edge.of[edge.steps()];
        let at = cell.of.iter().position(|c| *c == last).unwrap_or(0);
        let rest: Vec<usize> = (1..n - 1).rev().map(|k| cell.of[(at + k) % n]).collect();
        let share = if rest.len() == 1 { vec![0.5] } else { vec![0.0, 1.0] };
        self.between(edge, &Row { of: rest, share }, from);
    }

    /// Between two sides across from each other, with one step from one to the other. `sides` go round the area, and the first is the lower of the two.
    fn strip(&mut self, sides: [&Row; 4], from: usize) {
        let [low, right, high, left] = sides;
        let mut row = Cells::default();
        row.between(low, &high.back(), from);
        if right.steps() == 1 && left.steps() == 1 {
            self.0.append(&mut row.0);
            return;
        }
        if row.0.len() < 2 {
            // One cell: the places are on the two sides that go from one to the other.
            self.between(right, &left.back(), from + 1);
            return;
        }
        // The first cell has the last side as one edge, and the last cell the second.
        let n = row.0.len();
        for (i, c) in row.0.into_iter().enumerate() {
            if i == 0 && left.steps() > 1 {
                self.along(&c, left, from + 3);
            } else if i + 1 == n && right.steps() > 1 {
                self.along(&c, right, from + 1);
            } else {
                self.0.push(c);
            }
        }
    }
}

struct Making<'s, 'n, 'b> {
    all: &'s Surfaces<'n, 'b>,
    /// In the record's order.
    lines: Vec<Divided>,
    /// Which of them a line is, by its id.
    place: QuickMap<u32, usize>,
    /// Where the four corners of each bent area lie on the texture, in feet.
    tiles: QuickMap<u32, [Vec2; 4]>,
    /// By a point and an area at it: the way the skin faces there.
    points: QuickMap<(u32, u32), Vec3>,
    mesh: MeshBuilder,
    of: Vec<FaceOf>,
}

impl Making<'_, '_, '_> {
    /// Which way an area faces at one of its points: the same for all that hang together over soft lines there.
    fn point(&mut self, point: u32, area: u32) -> Vec3 {
        if let Some(n) = self.points.get(&(point, area)) {
            return *n;
        }
        let (all, net) = (self.all, self.all.net);
        let mut left = net.areas_at(point);
        while !left.is_empty() {
            let mut fan = vec![left.remove(0)];
            let mut k = 0;
            while k < fan.len() {
                for l in net.lines_at(point).iter().filter(|l| !net.is_hard(**l) && net.beside(**l).contains(&fan[k])).collect::<Vec<_>>() {
                    for a in net.beside(*l) {
                        if let Some(i) = left.iter().position(|x| x == a && !apart(all, point, *a, fan[k])) {
                            fan.push(left.remove(i));
                        }
                    }
                }
                k += 1;
            }
            // In the order of the areas at the point, so that it is the same however it was come by.
            fan.sort_unstable();
            let own: Vec<Rc<Own>> = fan.iter().map(|a| all.own(*a)).collect();
            let stiff = own.iter().any(|x| x.kind != AreaKind::Smooth);
            let sum = own.iter().filter(|x| !stiff || x.kind != AreaKind::Smooth).fold([0.0; 3], |s, x| add(&s, &x.faces_at(point)));
            let whole = own.iter().fold([0.0; 3], |s, x| add(&s, &x.normal));
            let n = square(&all.frame(), &if dot(&sum, &sum) > 1e-6 { sum } else { whole });
            fan.iter().for_each(|a| {
                self.points.insert((point, *a), n);
            });
        }
        self.points.get(&(point, area)).copied().unwrap_or([0.0, 0.0, 1.0])
    }

    /// The faces of an area.
    fn area(&mut self, area: u32, turned: bool) -> Result<(), SohError> {
        let surface = self.all.one(area)?;
        let mut corners: Vec<Corner> = vec![];
        let mut sides: Vec<Row> = vec![];
        for (k, side) in surface.own.sides.iter().enumerate() {
            let mut row = Row { of: vec![], share: vec![] };
            for (i, line) in side.lines.iter().enumerate() {
                let Some(at) = self.place.get(line).copied() else { continue };
                let along = self.all.net.goes_along(area, *line);
                let n = self.lines[at].at.len() - 1;
                for j in 0..n {
                    let d = &self.lines[at];
                    let m = if along { j } else { n - j };
                    let share = side.shares[i] + j as f64 / n as f64 * (side.shares[i + 1] - side.shares[i]);
                    let (p, soft) = (d.at[m], d.faces.get(m).copied());
                    let uv = if surface.patch.is_some() { on_rim(k, share) } else { surface.in_plane(&p) };
                    let normal = match soft {
                        _ if j == 0 => self.point(side.from[i], area),
                        Some(shared) => {
                            // Where an edge fades out into the line, from what the area has there itself to what both have, over the first third of the way.
                            let t = m as f64 / n as f64;
                            let w: f64 = [t, 1.0 - t].iter().zip(d.fades).filter(|x| x.1).map(|(t, _)| 1.0 - fade(3.0 * t, false)[0]).product();
                            if w < 1.0 { unit(&lerp(&surface.spot(uv).normal, &shared, w)) } else { shared }
                        }
                        None => surface.spot(uv).normal,
                    };
                    row.of.push(corners.len());
                    row.share.push(share);
                    corners.push(Corner { at: p, normal, uv, id: if j == 0 { side.from[i] } else { NO_POINT } });
                }
            }
            sides.push(row);
        }
        // Each side ends where the next one begins.
        let total = corners.len();
        for row in sides.iter_mut().filter(|r| !r.of.is_empty()) {
            let end = (row.of[row.of.len() - 1] + 1) % total;
            row.of.push(end);
            row.share.push(1.0);
        }
        let ring = &surface.own.sides;
        // The points that decide between two diagonals alike: the area's corners, or those of a face that is all of it.
        let mut ids: [u32; 4] = std::array::from_fn(|k| [k, k + 1].iter().find_map(|k| ring.get(k % 4)?.from.first().copied()).unwrap_or(NO_POINT));
        let mut cells = Cells::default();
        match <[Row; 4]>::try_from(sides) {
            Ok(sides) if surface.kind != AreaKind::Flat => {
                if ring[2].lines.is_empty() {
                    self.to_tip(&surface, &sides, &mut corners, &mut cells);
                } else {
                    self.bent(&surface, &sides, &mut corners, &mut cells);
                }
            }
            _ if total > 4 => return self.flat(area, &surface, &corners),
            _ => {
                ids = std::array::from_fn(|k| corners.get(k).map_or(NO_POINT, |c| c.id));
                cells.put(&(0..total).collect::<Vec<_>>(), 0);
            }
        }
        let turned = turned && cells.0.len() == 1;
        let tex = self.laid(area, &surface, &corners);
        // Between straight lines the two triangles of four bent corners are lit each by itself once they fold at an angle that is an edge to the eye.
        let ruled = surface.own.straight() == [true; 2];
        let hard = self.all.net.lines_of(area).iter().all(|l| self.all.net.is_hard(*l));
        for c in &cells.0 {
            let from = self.mesh.faces();
            let put = |m: &mut Self, of: &[usize]| m.face(area, &of.iter().map(|k| (corners[*k], tex[*k])).collect::<Vec<_>>());
            let &[p, q, r, s] = &c.of[..] else {
                put(self, &c.of);
                continue;
            };
            let at = [p, q, r, s].map(|k| corners[k].at);
            let n = unit(&newell(&at));
            if is_good_quad(&at, &n) {
                put(self, &c.of);
                continue;
            }
            let ways = [[[p, q, r], [p, r, s]], [[q, r, s], [q, s, p]]];
            let holds = |way: &[[usize; 3]; 2]| {
                way.iter().all(|t| {
                    let [a, b, c] = t.map(|k| corners[k].at);
                    !tri_collapsed(&[a, b, c]) && dot(&cross(&sub(&b, &a), &sub(&c, &a)), &n) > 0.0
                })
            };
            let first = usize::from(short_way(&at, &std::array::from_fn(|k| ids[(c.from + k) % 4])) == turned);
            let way = if !holds(&ways[first]) && holds(&ways[1 - first]) { 1 - first } else { first };
            let faces = ways[way].map(|t| {
                let [a, b, c] = t.map(|k| corners[k].at);
                unit(&cross(&sub(&b, &a), &sub(&c, &a)))
            });
            if ruled && dot(&faces[0], &faces[1]) < FADES {
                for (t, own) in ways[way].iter().zip(faces) {
                    let lit = |k: usize| if hard || dot(&corners[k].normal, &own) < FADES { own } else { corners[k].normal };
                    self.face(area, &t.map(|k| (Corner { normal: lit(k), ..corners[k] }, tex[k])));
                }
            } else {
                ways[way].iter().for_each(|t| put(self, t));
            }
            if self.mesh.faces() > from + 1 {
                self.mesh.one_face(from..self.mesh.faces());
            }
        }
        Ok(())
    }

    /// A corner inside an area.
    fn inside(surface: &Surface, uv: [f64; 2], corners: &mut Vec<Corner>) -> usize {
        let s = surface.spot(uv);
        corners.push(Corner { at: s.at, normal: s.normal, uv, id: NO_POINT });
        corners.len() - 1
    }

    /// The cells of an area that isn't level, with four sides of its own.
    fn bent(&self, surface: &Surface, sides: &[Row; 4], corners: &mut Vec<Corner>, cells: &mut Cells) {
        let most = [0, 1].map(|k| sides[k].steps().max(sides[k + 2].steps()));
        let [along_v, along_u] = surface.own.straight();
        let strip = match (surface.kind, along_v, along_u) {
            // Straight both ways and not level: divided along the one that its neighbors divide more.
            (AreaKind::OneWay, true, true) => Some(usize::from(most[1] > most[0])),
            (AreaKind::OneWay, along_v, _) => Some(usize::from(!along_v)),
            _ if most[1] == 1 => Some(0),
            _ if most[0] == 1 => Some(1),
            _ => None,
        };
        if let Some(k) = strip {
            cells.strip([0, 1, 2, 3].map(|i| &sides[(i + k) % 4]), k);
            return;
        }
        // The places inside go by the side with more steps, or with more lines where they have as many.
        let lines = |k: usize| surface.own.sides[k].lines.len();
        // Along `u` by sides 0 and 2, along `v` by sides 1 and 3; the second of each runs the other way.
        let shares = |a: usize, b: usize| if (sides[a].steps(), lines(a)) >= (sides[b].steps(), lines(b)) { sides[a].share.clone() } else { sides[b].back().share };
        let (us, vs) = (shares(0, 2), shares(1, 3));
        let (n, m) = (us.len() - 1, vs.len() - 1);
        let first = corners.len();
        for v in &vs[1..m] {
            for u in &us[1..n] {
                Self::inside(surface, [*u, *v], corners);
            }
        }
        let at = |i: usize, j: usize| first + (j - 1) * (n - 1) + i - 1;
        for j in 1..m - 1 {
            for i in 1..n - 1 {
                cells.put(&[at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)], 0);
            }
        }
        // The frame between them and the rim: a side whose steps are those inside goes on in rows of four, another is parted into triangles.
        let back = |l: &[f64]| l.iter().rev().map(|s| 1.0 - s).collect::<Vec<f64>>();
        let even = [sides[0].as_even(&us), sides[1].as_even(&vs), sides[2].as_even(&back(&us)), sides[3].as_even(&back(&vs))];
        let inner: [Row; 4] = [
            Row { of: (1..n).map(|i| at(i, 1)).collect(), share: us[1..n].to_vec() },
            Row { of: (1..m).map(|j| at(n - 1, j)).collect(), share: vs[1..m].to_vec() },
            Row { of: (1..n).rev().map(|i| at(i, m - 1)).collect(), share: back(&us[1..n]) },
            Row { of: (1..m).rev().map(|j| at(1, j)).collect(), share: back(&vs[1..m]) },
        ];
        for k in 0..4 {
            let (o, i, before) = (&sides[k], &inner[k], &sides[(k + 3) % 4]);
            let four = even[k] && even[(k + 3) % 4];
            if four {
                cells.put(&[o.of[0], o.of[1], i.of[0], before.of[before.steps() - 1]], k);
            }
            if !even[k] {
                cells.between(o, i, k);
                continue;
            }
            if !four {
                cells.put(&[o.of[0], o.of[1], i.of[0]], k);
            }
            for j in 1..i.of.len() {
                cells.put(&[o.of[j], o.of[j + 1], i.of[j], i.of[j - 1]], k);
            }
            if !even[(k + 1) % 4] {
                let l = o.steps();
                cells.put(&[o.of[l - 1], o.of[l], i.of[i.of.len() - 1]], k);
            }
        }
    }

    /// The cells of a cone's side: from each step of its bent side to the tip, which faces in each as the middle of the step does.
    fn to_tip(&self, surface: &Surface, sides: &[Row; 4], corners: &mut Vec<Corner>, cells: &mut Cells) {
        let [low, right, _, left] = sides;
        let Some(tip) = left.of.first().copied() else { return };
        let mut row = Cells::default();
        for i in 0..low.steps() {
            let uv = [(low.share[i] + low.share[i + 1]) / 2.0, 1.0];
            corners.push(Corner { at: corners[tip].at, normal: surface.spot(uv).normal, uv, id: corners[tip].id });
            row.0.push(Cell { of: vec![low.of[i], low.of[i + 1], corners.len() - 1], from: 0 });
        }
        let n = row.0.len();
        for (i, c) in row.0.iter().enumerate() {
            let (more, tip) = ((i == 0 && left.steps() > 1, i + 1 == n && right.steps() > 1), c.of[2]);
            // The sides' own places at the tip are this cell's.
            let up = |r: &Row| Row { of: r.of.iter().map(|x| if corners[*x].uv[1] == 1.0 { tip } else { *x }).collect(), share: r.share.clone() };
            match more {
                (true, true) => cells.between(&up(right), &up(left).back(), 1),
                (true, false) => cells.along(c, &up(left), 3),
                (false, true) => cells.along(c, &up(right), 1),
                _ => cells.put(&c.of, c.from),
            }
        }
    }

    /// A flat area with more than four corners: triangles that are one face.
    fn flat(&mut self, area: u32, surface: &Surface, corners: &[Corner]) -> Result<(), SohError> {
        let places: Vec<Vec3> = corners.iter().map(|c| c.at).collect();
        let no = || SohError::new(format!("the outline of the face at {} crosses itself or has no width; move its points so that it doesn't", point_text(&center(&places))));
        let axes = plane_axes(&surface.normal);
        let flat: Vec<Vec2> = places.iter().map(|p| axes.map(|a| dot(p, &a))).collect();
        let n = flat.len() as u32;
        let sides: Vec<[u32; 2]> = (0..n).map(|i| [i, (i + 1) % n]).collect();
        let mut tris = triangulate(&flat, &sides, "this face").map_err(|_| no())?.tris;
        tris.retain(|t| inside2(&[0, 1].map(|k| t.iter().map(|i| flat[*i as usize][k]).sum::<f64>() / 3.0), &flat));
        if tris.len() + 2 != flat.len() {
            return Err(no());
        }
        let tex = self.laid(area, surface, corners);
        let from = self.mesh.faces();
        for t in tris {
            self.face(area, &t.map(|i| (corners[i as usize], tex[i as usize])));
        }
        if surface.kind == AreaKind::Flat && self.mesh.faces() > from {
            self.mesh.one_face(from..self.mesh.faces());
        }
        Ok(())
    }

    /// Where the corners of an area lie on the texture, in tiles.
    fn laid(&self, area: u32, surface: &Surface, corners: &[Corner]) -> Vec<Vec2> {
        let Some(t) = self.tiles.get(&area) else {
            return laid_polygon(&corners.iter().map(|c| c.at).collect::<Vec<_>>(), &surface.normal);
        };
        let between = |a: f64, b: f64, x: f64| a + (b - a) * x;
        corners.iter().map(|c| [0, 1].map(|k| fround(between(between(t[0][k], t[1][k], c.uv[0]), between(t[3][k], t[2][k], c.uv[0]), c.uv[1]) / TILE_FT))).collect()
    }

    /// The bent areas laid out flat, each beside one that is laid already where a soft line joins them.
    fn unrolled(&self) -> QuickMap<u32, [Vec2; 4]> {
        let (all, net) = (self.all, self.all.net);
        let mut out: QuickMap<u32, [Vec2; 4]> = QuickMap::default();
        let bent = |a: u32| Some(all.own(a)).filter(|x| x.plain.is_some() && all.kind(a) != AreaKind::Flat);
        let long = |x: &Own| -> [f64; 4] {
            std::array::from_fn(|k| x.sides[k].lines.iter().filter_map(|l| self.place.get(l)).flat_map(|i| self.lines[*i].at.windows(2)).map(|w| distance(&w[0], &w[1])).sum())
        };
        let on = |p: Vec2, w: Vec2, far: f64| [p[0] + w[0] * far, p[1] + w[1] * far];
        // A quarter turn counterclockwise: from along a side to into its area.
        let inward = |w: Vec2| [-w[1], w[0]];
        for a in &net.body.areas {
            let Some(own) = bent(a.id).filter(|_| !out.contains_key(&a.id)) else { continue };
            // The first of its kind lies as upright as a quarter turn can have it.
            let ways = texture_axes(&square(&all.frame(), &own.normal));
            let c: [Vec3; 4] = std::array::from_fn(|k| net.out(&own.sides[k].whole[0]));
            let along = sub(&add(&c[1], &c[2]), &add(&c[0], &c[3]));
            let [x, y] = ways.map(|w| dot(&along, &w));
            let e = if x.abs() >= y.abs() { [x.signum(), 0.0] } else { [0.0, y.signum()] };
            let (w, l) = (inward(e), long(&own));
            let (t1, t3) = (on([0.0; 2], e, l[0]), on([0.0; 2], w, l[3]));
            let (p, q) = (on(t1, w, l[1]), on(t3, e, if own.sides[2].lines.is_empty() { l[0] } else { l[2] }));
            let t = [[0.0; 2], t1, [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0], t3];
            let least = [0, 1].map(|k| t.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min));
            out.insert(a.id, t.map(|p| [p[0] - least[0], p[1] - least[1]]));
            let mut next = VecDeque::from([a.id]);
            while let Some(from) = next.pop_front() {
                let (own, t) = (all.own(from), out[&from]);
                for (k, side) in own.sides.iter().enumerate() {
                    let [line] = side.lines[..] else { continue };
                    if net.is_hard(line) {
                        continue;
                    }
                    for b in net.beside(line).iter().filter(|b| **b != from) {
                        let Some(x) = bent(*b).filter(|_| !out.contains_key(b)) else { continue };
                        let Some((m, _)) = x.holds(line).filter(|(m, _)| x.sides[*m].lines.len() == 1) else { continue };
                        // It goes along the line the other way.
                        let (p, q, l) = (t[(k + 1) % 4], t[k], long(&x));
                        let far = hypot2(q[0] - p[0], q[1] - p[1]).max(1e-9);
                        let w = inward([(q[0] - p[0]) / far, (q[1] - p[1]) / far]);
                        let mut u = [[0.0; 2]; 4];
                        (u[m], u[(m + 1) % 4], u[(m + 2) % 4], u[(m + 3) % 4]) = (p, q, on(q, w, l[(m + 1) % 4]), on(p, w, l[(m + 3) % 4]));
                        out.insert(*b, u);
                        next.push_back(*b);
                    }
                }
            }
        }
        out
    }

    /// Stores a face of three corners, or of four that are flat, counterclockwise from outside.
    fn face(&mut self, area: u32, c: &[(Corner, Vec2)]) {
        let triangles: &[[usize; 3]] = if c.len() == 4 { &[[0, 3, 2], [2, 1, 0]] } else { &[[0, 2, 1]] };
        let at = |t: &[usize; 3]| t.map(|k| c[k].0.at);
        if c.len() == 3 && tri_collapsed(&at(&triangles[0])) {
            return;
        }
        for t in triangles {
            let [x, y, z] = at(t);
            // Stored clockwise.
            let own = unit(&cross(&sub(&z, &x), &sub(&y, &x)));
            for k in *t {
                let n = c[k].0.normal;
                let lit = if dot(&n, &own) >= fallback_min_dot() { n } else { own };
                self.mesh.corner(c[k].0.at, lit.map(|x| x + 0.0), c[k].1, &[0]);
            }
        }
        self.mesh.face(triangles.len() as u8, &[0], &[], None);
        self.of.push(FaceOf { area, uv: std::array::from_fn(|k| c[k.min(c.len() - 1)].0.uv) });
    }
}
