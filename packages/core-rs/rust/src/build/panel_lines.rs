// SPDX-License-Identifier: MIT
//! Panel lines on the hull: thin strips laid on the skin from a network of points, all in one Decal part, every strip showing one bar
//! (white ink on clear, 1-bit) in the network's color and opacity. The edits' arguments are in core-rs/src/api/sheets.ts, their readers in
//! texture/sheets/given.rs. Units are feet. Nothing here is the game's.
//!
//! **A run** goes from point to point in the plane that holds both and the mean of the hull's normals there, across every Hull and Mesh
//! face it meets. **Its strip** is what lies within half a strip's width of that plane: every face is cut by the same two planes, so
//! neighbors share their corners. Where the hull tilts sideways past 30 degrees the run gets a point, and a new plane, of its own.
//!
//! **Where strips meet** they are kept apart by half-way planes: round the point's normal N the strips stand in order, and between each two
//! neighbors one plane through the point holds N and halves the angle. Why that inks every spot once: seen along N a strip is a straight
//! band, whatever bends the hull makes under it, so the case is the flat one. There a spot of B's ink in A's sector is at a smaller angle to
//! A than to B, hence as near to A's middle, and A inks it too. The one thing that isn't exact: a run has one plane for both its ends, so it
//! holds N only where the hull doesn't twist between them. A tilt t of N against the plane makes the strip 1 / cos t as wide there (1.02 at
//! 10 degrees), a step at the strip's side. The plane between two strips is shared all the same, so nothing is inked twice.
//! - A cut has no end, but a run may come by its point again (round the ship, over a thin fin). So it acts only on the pieces of the strip
//!   up to where the strip is clear of its neighbor (`Run::reach`).
//! - N is the mean over a disc a little wider than the strip, so that a point just beside a hard edge isn't taken for one on flat hull.
//! - Two strips whose points don't touch know nothing of each other. A leg shorter than its corners take is closed up when it is shorter
//!   than the strip is wide, else refused; and `inked_twice` measures every two strips at the end.
//!
//! **The lift** belongs to the place on the skin, never to the strip: all strips that have a corner there lift it alike.

use crate::build::hull::kernel::{closest_on_tri, segment_distance};
use crate::build::new_part::{add_part_of_type, NewPartOptions, PartGeometry};
use crate::checks::diagnostics_shape::SLIVER_ALTITUDE_FT;
use crate::companion::surface::surface_of;
use crate::companion::surface_sheets::{only, unread_whole, with_lines, LineNetwork, MAX_LINE_POINTS, ON_MIRROR_FT};
use crate::companion::{Axis, Companion, Depth, SurfaceEntry, Text, TextureSource};
use crate::format::binary::QColor;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::{decode_face_attr, encode_face_attr, FaceAttr};
use crate::format::header::{Slot, Stored as StoredPng};
use crate::format::part_types::{DECAL, HULL, MESH};
use crate::format::parts::PartId;
use crate::geometry::rasterise::part_faces;
use crate::given::{plural, FacesOrAll, TypeOrName};
use crate::js::jsmath::{atan2, cos, sin};
use crate::js::jsnum::{fround, js_round, to_js_string};
use crate::js::json::Map;
use crate::mesh::{Columns, Mesh, MeshBuilder};
use crate::model::args::{is_int, FromValue};
use crate::model::change::{merge_changes, ChangeEvent};
use crate::model::commands::{delete_part, find_part, replace_geometry, write_mesh_faces, MeshFaces, ReplaceGeometryOpts};
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::rev::Rev;
use crate::texture::auto_density::{target_px_per_ft, BOARDING_FT};
use crate::texture::decal::{DECAL_OFFSET_FT, MARKING_OPACITY};
use crate::texture::image::{png_size, Image, PngOptions};
use crate::texture::overlay_parts::{overlay_parts, overlays_kept};
use crate::texture::pack_islands::recording_entry;
use crate::texture::sheets::given::{read_line_input, read_line_look, LINE_LOOK_KEYS};
use crate::texture::slots::with_slots;
use crate::texture::surface_state::{has_image, place_is_stale, with_entry};
use crate::texture::textures::{ApplySource, ApplyTexture, ApplyTextureOptions, ApplyTextureOptionsProjection};
use crate::texture::uv::{UvSelection, UvSelectionInclude};
use crate::vec3::{add, add_scaled, box_of, clamp, cross, distance, dot, length, lerp, mid, newell, scale, sub, unit_div_over, Bounds, Vec2, Vec3};
use crate::wire::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

const ADD: &str = "add panel lines";
const EDIT: &str = "change these panel lines";

pub fn register(makers: &mut Makers) {
    makers.own("addPanelLines", |a, _| {
        let lines = read_line_input(&a.value(0)?.unwrap_or(Value::Undef)).map_err(|w| refusal(ADD, &w))?;
        let opts: LineOpts = a.typed_or_default(1, "opts")?;
        Ok(Arc::new(AddPanelLines { lines, look: opts.look, join: opts.join }))
    });
    makers.own("editPanelLines", |a, _| Ok(Arc::new(EditPanelLines { part: a.id(0)?, patch: a.typed(1, "patch")? })));
}

#[derive(Clone, PartialEq, Debug)]
pub enum LineInput {
    Points(Vec<Vec<Vec3>>),
    Edges(Vec<[Vec3; 2]>),
}

#[derive(Clone, PartialEq, Default, Debug)]
pub struct LineLook {
    pub ink_ft: Option<f64>,
    pub opacity: Option<f64>,
    pub color: Option<[u8; 3]>,
    pub mirror: Option<(Axis, f64)>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct LinesPreview {
    /// The lines as they run over the hull, both sides.
    pub runs: Vec<Vec<Vec3>>,
    /// Why they can't be built, in the words the edit refuses with.
    pub problem: Option<String>,
}

fn refusal(what: &str, why: &str) -> SohError {
    SohError::new(format!("can't {what}: {why}. Nothing was changed."))
}

// ------------------------------------------------------------------ the numbers

/// Two faces meet, and a point lies on a face, within this: a position is an f32, 6e-5 ft apart at 1,000 ft.
const JOIN_FT: f64 = 1e-4;
/// How far from the skin a point may be given; it is put on the skin.
const ONTO_SKIN_FT: f64 = 0.5;
/// How far past its point a corner's tip reaches, in ink widths: SVG's miter limit of 4, met at 29 degrees.
const TIP_INKS: f64 = 2.0;
/// The sine of the sideways tilt past which a run takes a new plane.
const TILTED: f64 = 0.5;
/// The sine of the tilt past which a face stands along the strip's side, like the wall of a box the line passes: no part of it.
const WALL: f64 = 0.9;
/// Faces that turn back on each other by more than some 155 degrees aren't one skin.
const FOLDED: f64 = -0.9;
/// Ink on ink that is let pass, in square feet.
const TWICE_FT2: f64 = 1e-4;
/// A corner is lifted at most so many times the gap: the bend of 120 degrees.
const MOST_LIFT: f64 = 2.0;
const DEFAULT_OPACITY: f64 = 0.25;
/// The default ink: this share of the hull's length, within these feet.
const INK_SHARE: f64 = 0.001;
const INK_RANGE_FT: [f64; 2] = [0.03, 0.5];
/// Lines chain where edges meet two by two and bend by less than 30 degrees.
const CHAIN_COS: f64 = 0.866;

/// How wide a network's strips are.
#[derive(Clone, Copy)]
struct Size {
    ink: f64,
    /// Half the strip's width: the ink's width, or less where the design's own bar has less clear beside its ink.
    half: f64,
    /// Ink on ink can't be seen.
    opaque: bool,
}

impl Size {
    fn of(net: &LineNetwork, bar: &Bar) -> Size {
        Size { ink: net.ink_ft, half: net.ink_ft * bar.half_inks(), opaque: net.opacity >= MARKING_OPACITY }
    }
    /// Points and lines nearer than this touch. Half an ink apart is a mistake to name, not a joint.
    fn touch(&self) -> f64 {
        self.ink / 4.0
    }
}

fn unit(a: &Vec3) -> Option<Vec3> {
    unit_div_over(a, length(a), 1e-12)
}

fn at3(p: &Vec3) -> String {
    format!("[{}]", p.map(|x| to_js_string(js_round(x * 100.0) / 100.0 + 0.0)).join(", "))
}

fn feet(x: f64) -> String {
    to_js_string(js_round(x * 1000.0) / 1000.0)
}

fn grown(b: &Bounds, by: f64) -> Bounds {
    Bounds { min: b.min.map(|x| x - by), max: b.max.map(|x| x + by) }
}

fn boxed(points: &[Vec3]) -> Bounds {
    box_of(points).unwrap_or(Bounds { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] })
}

fn meet(a: &Bounds, b: &Bounds) -> bool {
    (0..3).all(|k| a.min[k] <= b.max[k] && b.min[k] <= a.max[k])
}

/// The point of segment a b nearest to `p`, as the share of the way.
fn share_on(p: &Vec3, a: &Vec3, b: &Vec3) -> f64 {
    let d = sub(b, a);
    let l = dot(&d, &d);
    if l > 0.0 { clamp(dot(&sub(p, a), &d) / l, 0.0, 1.0) } else { 0.0 }
}

fn off_segment(p: &Vec3, a: &Vec3, b: &Vec3) -> f64 {
    distance(p, &lerp(a, b, share_on(p, a, b)))
}

/// How far `p` is from the endless line through a and b.
fn off_line(p: &Vec3, a: &Vec3, b: &Vec3) -> f64 {
    let ap = sub(p, a);
    unit(&sub(b, a)).map_or(length(&ap), |d| length(&sub(&ap, &scale(&d, dot(&ap, &d)))))
}

// ------------------------------------------------------------------ boxes in a tree

struct Node {
    b: Bounds,
    from: usize,
    to: usize,
    /// The second half's node; the first half's is the next one. 0 for a leaf.
    right: usize,
}

/// Things found by their boxes, whatever their sizes.
struct Boxes {
    nodes: Vec<Node>,
    items: Vec<u32>,
    of: Vec<Bounds>,
}

impl Boxes {
    fn new(of: Vec<Bounds>) -> Boxes {
        let n = of.len();
        let mut out = Boxes { nodes: vec![], items: (0..n as u32).collect(), of };
        if n > 0 {
            out.build(0, n);
        }
        out
    }

    fn build(&mut self, from: usize, to: usize) -> usize {
        let mut b = Bounds { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] };
        for i in &self.items[from..to] {
            let o = &self.of[*i as usize];
            for k in 0..3 {
                b.min[k] = b.min[k].min(o.min[k]);
                b.max[k] = b.max[k].max(o.max[k]);
            }
        }
        let me = self.nodes.len();
        self.nodes.push(Node { b, from, to, right: 0 });
        if to - from > 4 {
            let wide = |k: usize| b.max[k] - b.min[k];
            let axis = (1..3).fold(0, |a, k| if wide(k) > wide(a) { k } else { a });
            let middle = (to - from) / 2;
            let of = &self.of;
            let at = |i: &u32| of[*i as usize].min[axis] + of[*i as usize].max[axis];
            self.items[from..to].select_nth_unstable_by(middle, |x, y| at(x).total_cmp(&at(y)).then(x.cmp(y)));
            self.build(from, from + middle);
            self.nodes[me].right = self.build(from + middle, to);
        }
        me
    }

    /// Those whose boxes meet `b`, ascending.
    fn near(&self, b: &Bounds) -> Vec<u32> {
        let mut out = vec![];
        let mut open = if self.nodes.is_empty() { vec![] } else { vec![0] };
        while let Some(i) = open.pop() {
            let n = &self.nodes[i];
            if !meet(&n.b, b) {
                continue;
            }
            if n.right == 0 {
                out.extend(self.items[n.from..n.to].iter().filter(|i| meet(&self.of[**i as usize], b)));
            } else {
                open.extend([i + 1, n.right]);
            }
        }
        out.sort_unstable();
        out
    }
}

/// Points as one where they lie within `tol`.
struct Weld {
    tol: f64,
    points: Vec<Vec3>,
    cells: HashMap<[i64; 3], Vec<u32>>,
}

impl Weld {
    fn new(tol: f64) -> Weld {
        Weld { tol, points: vec![], cells: HashMap::new() }
    }

    fn cell(&self, p: &Vec3) -> [i64; 3] {
        p.map(|x| (x / self.tol).floor() as i64)
    }

    fn find(&self, p: &Vec3) -> Option<u32> {
        let c = self.cell(p);
        let mut best: Option<(f64, u32)> = None;
        for n in 0..27_i64 {
            let near = [c[0] + n % 3 - 1, c[1] + n / 3 % 3 - 1, c[2] + n / 9 - 1];
            for i in self.cells.get(&near).into_iter().flatten() {
                let d = distance(p, &self.points[*i as usize]);
                if d <= self.tol && best.is_none_or(|b| (d, *i) < b) {
                    best = Some((d, *i));
                }
            }
        }
        best.map(|b| b.1)
    }

    fn id(&mut self, p: &Vec3) -> u32 {
        self.find(p).unwrap_or_else(|| {
            let (i, c) = (self.points.len() as u32, self.cell(p));
            self.points.push(*p);
            self.cells.entry(c).or_default().push(i);
            i
        })
    }
}

// ------------------------------------------------------------------ the skin

struct Tri {
    /// Counterclockwise seen from outside.
    p: [Vec3; 3],
    n: Vec3,
    /// A sliver: its own normal is mostly rounding, so it has the stored one, and nothing is judged by it.
    thin: bool,
}

/// The faces lines are laid on.
struct Skin {
    tris: Vec<Tri>,
    tree: Boxes,
}

/// Where the skin is entered next: the face, and where the plane leaves it.
type Onward = (u32, Vec3);

impl Skin {
    /// The Hull and Mesh faces that reach into `within`, without the parts that lie over others.
    fn of(d: &Design, over: &BTreeSet<PartId>, within: &Bounds) -> Skin {
        Skin::from(d.parts.iter().filter(|p| matches!(p.ty, HULL | MESH) && !over.contains(&p.id)).filter_map(|p| part_faces(p)), within)
    }

    fn from<'m>(meshes: impl Iterator<Item = &'m Arc<Mesh>>, within: &Bounds) -> Skin {
        let mut tris = vec![];
        for m in meshes {
            for (p, stored) in m.shape.pos.view().tris().zip(m.nrm.view().tris()) {
                let p = p.map(|x| *x);
                if !meet(&boxed(&p), within) {
                    continue;
                }
                let c = cross(&sub(&p[1], &p[0]), &sub(&p[2], &p[0]));
                let twice = length(&c);
                if !(twice > 1e-14) {
                    continue;
                }
                let hint = add(&add(stored[0], stored[1]), stored[2]);
                // The game stores triangles clockwise from outside.
                let out = if dot(&c, &hint) > 0.0 { 1.0 } else { -1.0 };
                let longest = (0..3).fold(0.0_f64, |l, k| l.max(distance(&p[k], &p[(k + 1) % 3])));
                let own = scale(&c, out / twice);
                let thin = twice / longest < SLIVER_ALTITUDE_FT.min(longest * 1e-3);
                let n = if thin { unit(&hint).unwrap_or(own) } else { own };
                tris.push(Tri { p: if out > 0.0 { p } else { [p[0], p[2], p[1]] }, n, thin });
            }
        }
        let tree = Boxes::new(tris.iter().map(|t| boxed(&t.p)).collect());
        Skin { tris, tree }
    }

    fn tri(&self, t: u32) -> &Tri {
        &self.tris[t as usize]
    }

    /// The faces within `reach` of a point, with their distances.
    fn round(&self, p: &Vec3, reach: f64) -> Vec<(u32, f64)> {
        let near = self.tree.near(&grown(&boxed(&[*p]), reach));
        near.into_iter().map(|t| (t, distance(p, &closest_on_tri(p, &self.tri(t).p)))).filter(|x| x.1 <= reach).collect()
    }

    /// The nearest face within `reach`, one that faces `like` where several are as near.
    fn nearest(&self, p: &Vec3, like: Option<&Vec3>, reach: f64) -> Option<(u32, f64)> {
        let near = [0.01, 0.1, reach].into_iter().filter(|r| *r <= reach).map(|r| self.round(p, r)).find(|l| !l.is_empty())?;
        let least = near.iter().fold(f64::INFINITY, |l, x| l.min(x.1));
        let turned = |t: u32| u8::from(self.tri(t).thin) * 2 + u8::from(like.is_some_and(|n| dot(n, &self.tri(t).n) <= 0.0));
        near.into_iter().filter(|x| x.1 <= least + JOIN_FT).min_by_key(|x| (turned(x.0), x.0))
    }

    /// Whether two faces that touch can be one skin.
    fn one_skin(&self, a: u32, b: u32) -> bool {
        let (a, b) = (self.tri(a), self.tri(b));
        a.thin || b.thin || dot(&a.n, &b.n) > FOLDED
    }

    /// The faces on the other side of a piece a b of an edge of face `t`: several where the faces there are divided otherwise, and where
    /// more than two faces share it, the one that goes on straightest.
    fn across(&self, t: u32, a: &Vec3, b: &Vec3) -> Vec<u32> {
        let l = distance(a, b);
        let Some(way) = unit_div_over(&sub(b, a), l, 1e-6) else { return vec![] };
        let mut found: Vec<(f64, f64, f64, u32)> = vec![];
        for i in self.tree.near(&grown(&boxed(&[*a, *b]), JOIN_FT)) {
            if i == t || !self.one_skin(t, i) {
                continue;
            }
            let o = self.tri(i);
            for k in 0..3 {
                let (p, q) = (&o.p[k], &o.p[(k + 1) % 3]);
                let along = if distance(p, q) > l { off_line(a, p, q).max(off_line(b, p, q)) } else { off_line(p, a, b).max(off_line(q, a, b)) };
                if along > JOIN_FT {
                    continue;
                }
                let (x, y) = (dot(&sub(p, a), &way), dot(&sub(q, a), &way));
                let (lo, hi) = (x.min(y).max(0.0), x.max(y).min(l));
                if hi - lo > 1e-6 {
                    found.push((dot(&self.tri(t).n, &o.n), lo, hi, i));
                }
            }
        }
        found.sort_by(|x, y| y.0.total_cmp(&x.0).then(x.3.cmp(&y.3)));
        let mut out: Vec<(f64, f64, u32)> = vec![];
        for (_, lo, hi, i) in found {
            if out.iter().all(|(a, b, _)| hi.min(*b) - lo.max(*a) <= 1e-6) {
                out.push((lo, hi, i));
            }
        }
        out.into_iter().map(|x| x.2).collect()
    }

    /// Where the plane through `o` square to `m` crosses a face. None where it only touches it, or holds it.
    fn section(&self, t: u32, o: &Vec3, m: &Vec3) -> Option<[Vec3; 2]> {
        let p = &self.tri(t).p;
        let h = p.map(|x| Some(dot(&sub(&x, o), m)).filter(|h| h.abs() > 1e-7).unwrap_or(0.0));
        let mut at: Vec<Vec3> = (0..3).filter(|k| h[*k] == 0.0).map(|k| p[k]).collect();
        for k in 0..3 {
            let j = (k + 1) % 3;
            if h[k] * h[j] < 0.0 {
                at.push(lerp(&p[k], &p[j], h[k] / (h[k] - h[j])));
            }
        }
        if let [a, b] = at[..] { Some([a, b]) } else { None }
    }

    /// From `x` on, coming along `way` over face `t`: the next face the plane crosses, and where it leaves that one.
    fn onward(&self, x: &Vec3, t: u32, way: &Vec3, (o, m): (&Vec3, &Vec3), gone: &HashSet<u32>) -> Option<Onward> {
        let mut best: Option<([f64; 2], Onward)> = None;
        for (i, _) in self.round(x, 2.0 * JOIN_FT) {
            if gone.contains(&i) || !self.one_skin(t, i) {
                continue;
            }
            let Some(s) = self.section(i, o, m).filter(|[a, b]| off_segment(x, a, b) <= 2.0 * JOIN_FT) else { continue };
            for e in s {
                let Some(g) = unit_div_over(&sub(&e, x), distance(&e, x), 1e-6) else { continue };
                let on = dot(&g, way);
                // Back the way it came, on the face beside the edge it ran along.
                if on < -0.999 {
                    continue;
                }
                // To a millionth, so that of two halves of a flat face the way decides.
                let rank = [js_round(dot(&self.tri(t).n, &self.tri(i).n) * 1e6), on];
                if best.as_ref().is_none_or(|b| rank[0] > b.0[0] || rank[0] == b.0[0] && rank[1] > b.0[1]) {
                    best = Some((rank, (i, e)));
                }
            }
        }
        best.map(|b| b.1)
    }

    /// The hull's normal round a point: the mean over a disc, over the skin that hangs together there.
    fn normal_round(&self, p: &Vec3, first: u32, radius: f64) -> Vec3 {
        let (mut sum, mut seen, mut open) = ([0.0; 3], HashSet::from([first]), vec![first]);
        while let Some(t) = open.pop() {
            let tri = self.tri(t);
            sum = add_scaled(&sum, &tri.n, area_in_ball(p, radius, tri));
            for k in 0..3 {
                let (a, b) = (&tri.p[k], &tri.p[(k + 1) % 3]);
                if off_segment(p, a, b) < radius {
                    // The piece of the edge within reach: a long edge's rounding far off says nothing.
                    let (l, s) = (distance(a, b), share_on(p, a, b));
                    let (from, to) = ((s - radius / l).max(0.0), (s + radius / l).min(1.0));
                    open.extend(self.across(t, &lerp(a, b, from), &lerp(a, b, to)).into_iter().filter(|i| seen.insert(*i)));
                }
            }
        }
        unit(&sum).unwrap_or(self.tri(first).n)
    }

    /// How a corner at `p` on face `t` is lifted: along the mean of the skin's normals there, as far as keeps it the gap off each of the
    /// faces, at most MOST_LIFT times the gap.
    fn lift(&self, p: &Vec3, t: u32) -> Vec3 {
        let mut ways: Vec<Vec3> = vec![];
        for (i, _) in self.round(p, JOIN_FT) {
            let o = self.tri(i);
            if (i == t || !o.thin && self.one_skin(t, i)) && ways.iter().all(|w| dot(w, &o.n) < 0.9999) {
                ways.push(o.n);
            }
        }
        // In an order of their own, so that the sum is the same whoever asks.
        ways.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])).then(a[2].total_cmp(&b[2])));
        let g = unit(&ways.iter().fold([0.0; 3], |s, w| add(&s, w))).unwrap_or(self.tri(t).n);
        let least = ways.iter().fold(1.0_f64, |l, w| l.min(dot(&g, w)));
        scale(&g, DECAL_OFFSET_FT / least.max(1.0 / MOST_LIFT))
    }
}

/// The area of a triangle within a ball.
fn area_in_ball(p: &Vec3, radius: f64, t: &Tri) -> f64 {
    let h = dot(&sub(p, &t.p[0]), &t.n);
    let r2 = radius * radius - h * h;
    if r2 <= 0.0 {
        return 0.0;
    }
    let foot = add_scaled(p, &t.n, -h);
    let q = t.p.map(|x| sub(&x, &foot));
    let turn = |a: &Vec3, b: &Vec3| dot(&cross(a, b), &t.n);
    let sector = |a: &Vec3, b: &Vec3| 0.5 * r2 * atan2(turn(a, b), dot(a, b));
    let mut sum = 0.0;
    for k in 0..3 {
        let (a, b) = (&q[k], &q[(k + 1) % 3]);
        let d = sub(b, a);
        let (x, y, z) = (dot(&d, &d), dot(a, &d), dot(a, a) - r2);
        let root = y * y - x * z;
        let (from, to) = if root > 0.0 { ((-y - root.sqrt()) / x, (-y + root.sqrt()) / x) } else { (2.0, 2.0) };
        if from >= 1.0 || to <= 0.0 {
            sum += sector(a, b);
            continue;
        }
        let (i, o) = (lerp(a, b, from.max(0.0)), lerp(a, b, to.min(1.0)));
        sum += 0.5 * turn(&i, &o);
        sum += if from > 0.0 { sector(a, &i) } else { 0.0 };
        sum += if to < 1.0 { sector(&o, b) } else { 0.0 };
    }
    sum.max(0.0)
}

// ------------------------------------------------------------------ cutting

/// What is kept: every x with q · x at least c.
#[derive(Clone, Copy)]
struct Half {
    q: Vec3,
    c: f64,
}

impl Half {
    fn through(p: &Vec3, q: Vec3) -> Half {
        Half { q, c: dot(p, &q) }
    }
}

/// A corner, and which edge of its face the side to the next corner lies on (0 to 2); INSIDE for a cut.
type Corner = (Vec3, u8);
const INSIDE: u8 = 3;

/// A convex polygon cut to a half (Sutherland and Hodgman).
fn cut(poly: &[Corner], k: &Half) -> Vec<Corner> {
    let h: Vec<f64> = poly.iter().map(|x| Some(dot(&x.0, &k.q) - k.c).filter(|h| h.abs() > 1e-9).unwrap_or(0.0)).collect();
    if h.iter().all(|x| *x >= 0.0) {
        return poly.to_vec();
    }
    let mut out = Vec::with_capacity(poly.len() + 1);
    for (i, (a, side)) in poly.iter().enumerate() {
        let j = (i + 1) % poly.len();
        let crossing = || lerp(a, &poly[j].0, h[i] / (h[i] - h[j]));
        if h[i] >= 0.0 {
            // On the cut with the next one outside, the side from here on is the cut's.
            out.push((*a, if h[i] == 0.0 && h[j] < 0.0 { INSIDE } else { *side }));
            if h[i] > 0.0 && h[j] < 0.0 {
                out.push((crossing(), INSIDE));
            }
        } else if h[j] > 0.0 {
            out.push((crossing(), *side));
        }
    }
    if out.len() < 3 { vec![] } else { out }
}

fn area(poly: &[Corner]) -> f64 {
    let p: Vec<Vec3> = poly.iter().map(|x| x.0).collect();
    // From a corner of its own, or the sums of a small one far out lose their digits.
    let near: Vec<Vec3> = p.iter().map(|x| sub(x, &p[0])).collect();
    length(&newell(&near)) / 2.0
}

// ------------------------------------------------------------------ a run and its strip

#[derive(Clone)]
struct Step {
    tri: u32,
    a: Vec3,
    b: Vec3,
    /// How far along the run `a` is: below 0 before the run's first point.
    at: f64,
}

impl Step {
    fn long(&self) -> f64 {
        distance(&self.a, &self.b)
    }
}

/// From one point to another over the skin, and a little past both.
#[derive(Clone)]
struct Run {
    a: u32,
    b: u32,
    /// The plane: a point of it, and its normal, to the left of the way seen from outside.
    o: Vec3,
    m: Vec3,
    steps: Arc<Vec<Step>>,
    len: f64,
    /// Its strip before anything is cut off at its ends, worked out once.
    uncut: Arc<OnceLock<Vec<Piece>>>,
}

/// What a strip has on one face, and how much of the run that is.
#[derive(Clone)]
struct Piece {
    tri: u32,
    poly: Vec<Corner>,
    lo: f64,
    hi: f64,
}

impl Run {
    fn starts(&self) -> f64 {
        self.steps.first().map_or(0.0, |s| s.at)
    }

    fn stops(&self) -> f64 {
        self.steps.last().map_or(0.0, |s| s.at + s.long())
    }

    fn at(&self, s: f64) -> Vec3 {
        let i = self.steps.partition_point(|x| x.at <= s).max(1) - 1;
        self.steps.get(i).map_or(self.o, |x| lerp(&x.a, &x.b, if x.long() > 0.0 { clamp((s - x.at) / x.long(), 0.0, 1.0) } else { 0.0 }))
    }

    /// How far along the run a point near it is, looked for between `lo` and `hi`: a run may come by the same place twice.
    fn along(&self, p: &Vec3, lo: f64, hi: f64) -> f64 {
        let from = self.steps.partition_point(|x| x.at + x.long() < lo).min(self.steps.len().max(1) - 1);
        let mut best = (f64::INFINITY, 0.0);
        for x in self.steps[from..].iter().take_while(|x| x.at <= hi.max(self.steps[from].at)) {
            let t = share_on(p, &x.a, &x.b);
            let d = distance(p, &lerp(&x.a, &x.b, t));
            if d < best.0 {
                best = (d, x.at + t * x.long());
            }
        }
        best.1
    }

    /// The middle line from point to point.
    fn line(&self) -> Vec<Vec3> {
        let own = self.steps.iter().filter(|x| x.at >= -1e-9 && x.at < self.len - 1e-9);
        let mut out: Vec<Vec3> = own.clone().take(1).map(|x| x.a).collect();
        out.extend(own.map(|x| x.b));
        out
    }

    /// Where the hull tilts sideways under it past TILTED, most of all places. Not where it runs along an edge: there it is tilted alike
    /// on both sides.
    fn tilted(&self, skin: &Skin) -> Option<f64> {
        let mut worst: Option<(f64, f64)> = None;
        for x in self.steps.iter().filter(|x| x.at >= -1e-9 && x.at < self.len - 1e-9) {
            let t = skin.tri(x.tri);
            let tilt = dot(&t.n, &self.m).abs();
            let middle = mid(&x.a, &x.b);
            let on_edge = (0..3).any(|k| off_segment(&middle, &t.p[k], &t.p[(k + 1) % 3]) <= JOIN_FT);
            if !t.thin && !on_edge && tilt > TILTED && worst.is_none_or(|w| tilt > w.0 + 1e-9) {
                worst = Some((tilt, x.at + x.long() / 2.0));
            }
        }
        worst.map(|w| w.1)
    }

    /// What of the skin lies in the strip. From the faces the run crosses it spreads sideways, over edges inside the strip.
    fn pieces(&self, skin: &Skin, half: f64) -> Vec<Piece> {
        let sides = [Half { q: self.m, c: dot(&self.o, &self.m) - half }, Half { q: scale(&self.m, -1.0), c: -dot(&self.o, &self.m) - half }];
        let within = |t: u32| {
            let p = &skin.tri(t).p;
            sides.iter().fold(vec![(p[0], 0), (p[1], 1), (p[2], 2)], |poly, s| if poly.is_empty() { poly } else { cut(&poly, s) })
        };
        let span = |poly: &[Corner], lo: f64, hi: f64| poly.iter().map(|x| self.along(&x.0, lo, hi)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), s| (a.min(s), b.max(s)));
        let (first, last) = (self.starts() + 1e-7, self.stops() - 1e-7);
        let (mut out, mut seen): (Vec<Piece>, HashSet<u32>) = (vec![], HashSet::new());
        for x in self.steps.iter() {
            if seen.insert(x.tri) {
                let poly = within(x.tri);
                let (lo, hi) = span(&poly, x.at - 8.0 * half, x.at + x.long() + 8.0 * half);
                if !poly.is_empty() {
                    out.push(Piece { tri: x.tri, poly, lo: lo.min(x.at), hi: hi.max(x.at + x.long()) });
                }
            }
        }
        let mut i = 0;
        while i < out.len() {
            for k in 0..out[i].poly.len() {
                let ((a, side), (b, _)) = (out[i].poly[k], out[i].poly[(k + 1) % out[i].poly.len()]);
                if side == INSIDE {
                    continue;
                }
                for t in skin.across(out[i].tri, &a, &b) {
                    let face = skin.tri(t);
                    if seen.contains(&t) || !face.thin && dot(&face.n, &self.m).abs() > WALL {
                        continue;
                    }
                    let poly = within(t);
                    if poly.is_empty() {
                        continue;
                    }
                    let (lo, hi) = span(&[(a, 0), (b, 0)], out[i].lo - 8.0 * half, out[i].hi + 8.0 * half);
                    let far = poly.iter().fold(0.0_f64, |f, x| f.max(distance(&x.0, &a))) + 8.0 * half;
                    let (lo, hi) = span(&poly, lo - far, hi + far);
                    if hi > first && lo < last {
                        seen.insert(t);
                        out.push(Piece { tri: t, poly, lo, hi });
                    }
                }
            }
            i += 1;
        }
        out
    }
}

/// One end of a run at its point, among the others there.
struct End {
    /// Away from the point, square to N.
    way: Vec3,
    n: Vec3,
    /// Half the angle to the next strip on its left, and on its right; None at a free end.
    halves: Option<[f64; 2]>,
}

impl End {
    fn free(way: Vec3, n: Vec3) -> End {
        End { way, n, halves: None }
    }

    /// The planes that end the strip at point `p`.
    fn cuts(&self, p: &Vec3, ink: f64) -> Vec<Half> {
        let Some(halves) = self.halves else { return vec![Half::through(p, self.way)] };
        let left = cross(&self.n, &self.way);
        let mut out = vec![];
        for (angle, side) in halves.into_iter().zip([left, scale(&left, -1.0)]) {
            let (c, s) = (cos(angle), sin(angle));
            out.push(Half::through(p, add_scaled(&scale(&self.way, s), &side, -c)));
            if angle > PI / 2.0 + 1e-9 {
                // The outer side of a corner: its tip is cut off square to the half-way line, for both strips alike.
                let between = add_scaled(&scale(&self.way, c), &side, s);
                out.push(Half { q: scale(&between, -1.0), c: -dot(p, &between) - TIP_INKS * ink });
            }
        }
        out
    }

    /// How far from the point its neighbor on a side takes some of the `half` of it, seen along N.
    fn setback(&self, side: usize, half: f64) -> f64 {
        self.halves.map_or(0.0, |h| if h[side] < PI / 2.0 - 1e-9 { half * cos(h[side]) / sin(h[side]).max(1e-9) } else { 0.0 })
    }

    /// How much of the run from this end its cuts act on: until the strip is clear of both neighbors, seen along N.
    fn reach(&self, run: &Run, p: &Vec3, from_a: bool, half: f64) -> f64 {
        let tilt = dot(&run.m, &self.n);
        let half = half / (1.0 - tilt * tilt).sqrt().max(0.3);
        let clear = self.setback(0, half).max(self.setback(1, half)) + half / 4.0;
        let past = |x: &Vec3| dot(&sub(x, p), &self.way) >= clear;
        let own = |x: &&Step| x.at + x.long() > 1e-9 && x.at < run.len - 1e-9;
        let found = if from_a { run.steps.iter().filter(own).find(|x| past(&x.b)).map(|x| (x, x.a, x.b)) } else { run.steps.iter().rev().filter(own).find(|x| past(&x.a)).map(|x| (x, x.b, x.a)) };
        found.map_or(run.len, |(x, near, far)| {
            let (u, v) = (dot(&sub(&near, p), &self.way), dot(&sub(&far, p), &self.way));
            let there = if v > u { clamp((clear - u) / (v - u), 0.0, 1.0) } else { 0.0 } * x.long();
            if from_a { x.at + there } else { run.len - (x.at + x.long() - there) }
        })
    }
}

/// A strip cut at both its ends.
struct Strip {
    line: u32,
    run: usize,
    pieces: Vec<Piece>,
}

// ------------------------------------------------------------------ from points to strips

/// A piece of a line from one point to the next, on one side of the ship.
#[derive(Clone, Copy)]
struct Leg {
    a: u32,
    b: u32,
    /// The same in the record's own points; `far` on the other side of its mirror plane.
    own: [u32; 2],
    far: bool,
    line: u32,
}

/// The points on both sides as one where they are one, each with the record's point it is of; and every leg once.
struct Both {
    points: Vec<Vec3>,
    of: Vec<(u32, bool)>,
    legs: Vec<Leg>,
}

fn pair(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

/// Which line has each pair of neighbors first.
fn line_by_pair(lines: &[Vec<u32>]) -> HashMap<(u32, u32), u32> {
    let mut out = HashMap::new();
    for (i, l) in lines.iter().enumerate() {
        l.windows(2).for_each(|w| {
            out.entry(pair(w[0], w[1])).or_insert(i as u32);
        });
    }
    out
}

fn both(net: &LineNetwork) -> Both {
    let (points, lines) = net.both_sides();
    let n = net.points.len();
    // `both_sides` appends the twins of the points off the plane, in their order.
    let off = |i: &u32| net.mirror.is_some_and(|(axis, at)| !((net.points[*i as usize][axis as usize] - at).abs() <= ON_MIRROR_FT));
    let twins: Vec<u32> = (0..n as u32).filter(off).collect();
    let own = |i: u32| if (i as usize) < n { (i, false) } else { (twins[i as usize - n], true) };
    let mut weld = Weld::new(1e-3);
    let at: Vec<u32> = points.iter().map(|p| weld.id(p)).collect();
    let mut of = vec![(u32::MAX, false); weld.points.len()];
    at.iter().enumerate().rev().for_each(|(i, w)| of[*w as usize] = own(i as u32));
    let line_of = line_by_pair(&net.lines);
    let (mut legs, mut seen) = (vec![], HashSet::new());
    for (k, l) in lines.iter().enumerate() {
        for w in l.windows(2) {
            let (a, b) = (at[w[0] as usize], at[w[1] as usize]);
            if a != b && seen.insert(pair(a, b)) {
                let (i, j) = (own(w[0]).0, own(w[1]).0);
                legs.push(Leg { a, b, own: [i, j], far: k >= net.lines.len(), line: line_of.get(&pair(i, j)).copied().unwrap_or(0) });
            }
        }
    }
    Both { points: weld.points, of, legs }
}

/// What the runs of a leg depend on, on one skin: its two points, the normals there, and the strip's width, all bit by bit.
type LegKey = [u64; 13];

/// A leg as it was laid: the points put in where the hull tilts, and the runs, whose points are numbered 0 and 1 for the leg's own and
/// from 2 on for those.
#[derive(Clone)]
struct KeptLeg {
    between: Vec<(Vec3, Option<Vec3>)>,
    runs: Result<Vec<Run>, String>,
}

/// A point, the way it is asked to face, and the strip's width.
type NormalKey = ([u64; 4], Option<[u64; 3]>);

/// What the traces before this one worked out on the same skin. What one preview doesn't ask for is dropped by the next, so a line that
/// is drawn leaves nothing behind.
#[derive(Default)]
struct Memo {
    was: (HashMap<LegKey, KeptLeg>, HashMap<NormalKey, (Vec3, Vec3)>),
    now: (HashMap<LegKey, KeptLeg>, HashMap<NormalKey, (Vec3, Vec3)>),
}

impl Memo {
    fn next(&mut self) {
        self.was = std::mem::take(&mut self.now);
    }

    fn leg(&mut self, k: &LegKey) -> Option<KeptLeg> {
        if let Some(l) = self.was.0.remove(k) {
            self.now.0.insert(*k, l);
        }
        self.now.0.get(k).cloned()
    }

    fn normal(&mut self, k: &NormalKey) -> Option<(Vec3, Vec3)> {
        if let Some(n) = self.was.1.remove(k) {
            self.now.1.insert(*k, n);
        }
        self.now.1.get(k).copied()
    }
}

/// A skin, and what is known of lines on it when it is a preview's.
#[derive(Clone, Copy)]
struct On<'s> {
    skin: &'s Skin,
    memo: Option<&'s Mutex<Memo>>,
}

impl<'s> From<&'s Skin> for On<'s> {
    fn from(skin: &'s Skin) -> On<'s> {
        On { skin, memo: None }
    }
}

fn bits(p: &Vec3) -> [u64; 3] {
    p.map(f64::to_bits)
}

fn held(m: &Mutex<Memo>) -> std::sync::MutexGuard<'_, Memo> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The runs of a network's legs on a skin, each worked out once.
struct Trace<'s> {
    skin: &'s Skin,
    memo: Option<&'s Mutex<Memo>>,
    size: Size,
    points: Vec<Vec3>,
    normals: Vec<Option<Vec3>>,
    runs: Vec<Run>,
    /// By a leg's points: its runs in order, or why there are none.
    by_leg: HashMap<(u32, u32), Result<Vec<usize>, String>>,
}

impl<'s> Trace<'s> {
    fn new(on: impl Into<On<'s>>, size: Size, points: Vec<Vec3>) -> Trace<'s> {
        let (normals, On { skin, memo }) = (vec![None; points.len()], on.into());
        Trace { skin, memo, size, points, normals, runs: vec![], by_leg: HashMap::new() }
    }

    /// The normal round a point, which is put on the skin first.
    fn normal(&mut self, i: u32, like: Option<&Vec3>) -> Result<Vec3, String> {
        if let Some(n) = self.normals[i as usize] {
            return Ok(n);
        }
        let p = self.points[i as usize];
        let [x, y, z] = bits(&p);
        let key = ([x, y, z, self.size.half.to_bits()], like.map(bits));
        if let Some((on, n)) = self.memo.and_then(|m| held(m).normal(&key)) {
            (self.points[i as usize], self.normals[i as usize]) = (on, Some(n));
            return Ok(n);
        }
        let (t, _) = self.skin.nearest(&p, like, ONTO_SKIN_FT).ok_or_else(|| format!("the hull isn't there at {} any more. Move that point onto the hull, or remove its line", at3(&p)))?;
        let on = closest_on_tri(&p, &self.skin.tri(t).p);
        let n = self.skin.normal_round(&on, t, 1.5 * self.size.half);
        self.points[i as usize] = on;
        self.normals[i as usize] = Some(n);
        if let Some(m) = self.memo {
            held(m).now.1.insert(key, (on, n));
        }
        Ok(n)
    }

    /// `leg` from what was laid before, or laid now and kept. The first thing a leg's run asks for is the normals at its two points, in
    /// this order, so asking here changes nothing.
    fn leg_kept(&mut self, m: &Mutex<Memo>, a: u32, b: u32) -> Result<Vec<usize>, String> {
        let first = self.normals[b as usize];
        let na = self.normal(a, first.as_ref())?;
        let nb = self.normal(b, Some(&na))?;
        let mut key = [self.size.half.to_bits(); 13];
        let ends = [self.points[a as usize], self.points[b as usize], na, nb];
        key.iter_mut().zip(ends.iter().flat_map(bits)).for_each(|(k, x)| *k = x);
        // The last stays the width.
        let (points, runs) = (self.points.len() as u32, self.runs.len());
        let known = held(m).leg(&key);
        if let Some(l) = known {
            let here = |i: u32| match i { 0 => a, 1 => b, i => points + i - 2 };
            l.between.iter().for_each(|(p, n)| {
                self.points.push(*p);
                self.normals.push(*n);
            });
            let laid = l.runs?;
            self.runs.extend(laid.into_iter().map(|r| Run { a: here(r.a), b: here(r.b), ..r }));
            return Ok((runs..self.runs.len()).collect());
        }
        let mut out = vec![];
        let made = self.divide(a, b, 0, &mut out).map(|()| out);
        let there = |i: u32| if i == a { 0 } else if i == b { 1 } else { i - points + 2 };
        let between = (points as usize..self.points.len()).map(|i| (self.points[i], self.normals[i])).collect();
        let laid = made.clone().map(|l| l.into_iter().map(|r| &self.runs[r]).map(|r| Run { a: there(r.a), b: there(r.b), ..r.clone() }).collect());
        held(m).now.0.insert(key, KeptLeg { between, runs: laid });
        made
    }

    /// The runs of a leg: one, or several where the hull tilts sideways under it.
    fn leg(&mut self, a: u32, b: u32) -> Result<Vec<usize>, String> {
        if let Some(known) = self.by_leg.get(&(a, b)) {
            return known.clone();
        }
        let made = match self.memo {
            Some(m) => self.leg_kept(m, a, b),
            None => {
                let mut out = vec![];
                self.divide(a, b, 0, &mut out).map(|()| out)
            }
        };
        self.by_leg.insert((a, b), made.clone());
        made
    }

    fn divide(&mut self, a: u32, b: u32, deep: u32, out: &mut Vec<usize>) -> Result<(), String> {
        let run = self.run(a, b)?;
        let least = 3.0 * self.size.half;
        if let Some(s) = run.tilted(self.skin).filter(|_| deep < 6 && run.len > 3.0 * least) {
            let s = if s < least || s > run.len - least { run.len / 2.0 } else { s };
            let c = self.points.len() as u32;
            self.points.push(run.at(s));
            let like = run.steps.iter().find(|x| x.at + x.long() >= s).map(|x| self.skin.tri(x.tri).n);
            self.normals.push(None);
            let (runs, had) = (self.runs.len(), out.len());
            let made = self.normal(c, like.as_ref()).and_then(|_| self.divide(a, c, deep + 1, out)).and_then(|()| self.divide(c, b, deep + 1, out));
            if made.is_ok() {
                return Ok(());
            }
            // The one plane reached the end; two that don't are no better.
            self.runs.truncate(runs);
            out.truncate(had);
        }
        out.push(self.runs.len());
        self.runs.push(run);
        Ok(())
    }

    fn run(&mut self, a: u32, b: u32) -> Result<Run, String> {
        let first = self.normals[b as usize];
        let na = self.normal(a, first.as_ref())?;
        let nb = self.normal(b, Some(&na))?;
        let (pa, pb) = (self.points[a as usize], self.points[b as usize]);
        let between = || format!("the hull at {} and at {} faces such different ways that the line between them could run anywhere. Put a point between them", at3(&pa), at3(&pb));
        let straight = distance(&pa, &pb);
        let u = unit_div_over(&sub(&pb, &pa), straight, 1e-9).ok_or_else(|| format!("two points of a line are both at {}", at3(&pa)))?;
        let sum = add(&na, &nb);
        let g = unit_div_over(&add_scaled(&sum, &u, -dot(&sum, &u)), length(&add_scaled(&sum, &u, -dot(&sum, &u))), 0.3).ok_or_else(between)?;
        if dot(&na, &g) < 0.1 || dot(&nb, &g) < 0.1 {
            return Err(between());
        }
        let m = cross(&g, &u);
        let own = self.walk((&pa, &na), (&pb, &nb), &u, &m, 8.0 * straight + 1.0).map_err(|p| {
            format!("the hull ends at {}, before the line from {} reaches {}. End the line there, or put points on the hull round the gap", at3(&p), at3(&pa), at3(&pb))
        })?;
        let len = own.last().map_or(0.0, |x| x.at + x.long());
        // Past both points, for the corners there.
        let past = 6.0 * self.size.half;
        let (Some(head), Some(tail)) = (own.first(), own.last()) else { return Err(between()) };
        let back = |x: &Step, from: &Vec3, to: &Vec3| (x.tri, unit(&sub(to, from)).unwrap_or(u));
        let ((ht, hw), (tt, tw)) = (back(head, &head.b, &head.a), back(tail, &tail.a, &tail.b));
        let mut steps: Vec<Step> = self.past(&pa, ht, &hw, (&pa, &m), past).into_iter().map(|x| Step { at: -x.at - x.long(), a: x.b, b: x.a, tri: x.tri }).collect();
        steps.reverse();
        let after = self.past(&pb, tt, &tw, (&pa, &m), past);
        steps.extend(own);
        steps.extend(after.into_iter().map(|x| Step { at: x.at + len, ..x }));
        Ok(Run { a, b, o: pa, m, steps: Arc::new(steps), len, uncut: Arc::default() })
    }

    /// From a to b in the plane, over the skin; or where the skin ends.
    fn walk(&self, (a, na): (&Vec3, &Vec3), (b, nb): (&Vec3, &Vec3), u: &Vec3, m: &Vec3, most: f64) -> Result<Vec<Step>, Vec3> {
        let skin = self.skin;
        let mut starts: Vec<(f64, u32, Vec3)> = vec![];
        for (t, _) in skin.round(a, 2.0 * JOIN_FT) {
            if !skin.tri(t).thin && dot(&skin.tri(t).n, na) < -0.2 {
                continue;
            }
            for e in skin.section(t, a, m).filter(|[p, q]| off_segment(a, p, q) <= 2.0 * JOIN_FT).into_iter().flatten() {
                let toward = unit_div_over(&sub(&e, a), distance(&e, a), 1e-6).map_or(0.0, |g| dot(&g, u));
                if toward > 0.01 {
                    starts.push((toward, t, e));
                }
            }
        }
        starts.sort_by(|x, y| y.0.total_cmp(&x.0).then(x.1.cmp(&y.1)));
        let mut ends: Option<Vec3> = None;
        for (_, t, e) in starts {
            let (mut steps, mut gone, mut at): (Vec<Step>, HashSet<u32>, f64) = (vec![], HashSet::new(), 0.0);
            let (mut t, mut x, mut e) = (t, *a, e);
            loop {
                if off_segment(b, &x, &e) <= 2.0 * JOIN_FT && (skin.tri(t).thin || dot(&skin.tri(t).n, nb) > -0.2) {
                    if distance(&x, b) > 1e-9 || steps.is_empty() {
                        steps.push(Step { tri: t, a: x, b: *b, at });
                    }
                    return Ok(steps);
                }
                let long = distance(&x, &e);
                steps.push(Step { tri: t, a: x, b: e, at });
                at += long;
                gone.insert(t);
                let way = unit(&sub(&e, &x)).unwrap_or(*u);
                x = e;
                match skin.onward(&x, t, &way, (a, m), &gone).filter(|_| at <= most) {
                    Some(next) => (t, e) = next,
                    None => break,
                }
            }
            ends = ends.or(Some(x));
        }
        Err(ends.unwrap_or(*a))
    }

    /// The way on from `x`, as far as `most` and the skin go.
    fn past(&self, x: &Vec3, t: u32, way: &Vec3, plane: (&Vec3, &Vec3), most: f64) -> Vec<Step> {
        let (mut out, mut gone, mut at): (Vec<Step>, HashSet<u32>, f64) = (vec![], HashSet::new(), 0.0);
        let (mut x, mut t, mut way) = (*x, t, *way);
        while at < most {
            let Some((next, e)) = self.skin.onward(&x, t, &way, plane, &gone) else { break };
            let long = distance(&x, &e);
            let to = if at + long > most { lerp(&x, &e, (most - at) / long) } else { e };
            out.push(Step { tri: next, a: x, b: to, at });
            gone.insert(next);
            way = unit(&sub(&e, &x)).unwrap_or(way);
            at += long;
            (x, t) = (e, next);
        }
        out
    }

    /// Every run's two ends among the others at their points.
    fn ends(&self, runs: &[(u32, usize)]) -> Vec<[End; 2]> {
        let normal = |p: u32| self.normals[p as usize].unwrap_or([0.0, 0.0, 1.0]);
        let mut out: Vec<[End; 2]> = vec![];
        let mut at: BTreeMap<u32, Vec<(usize, usize)>> = BTreeMap::new();
        for (i, (_, r)) in runs.iter().enumerate() {
            let run = &self.runs[*r];
            let end = |p: u32, turned: f64| {
                let n = normal(p);
                End::free(unit(&scale(&cross(&run.m, &n), turned)).unwrap_or([1.0, 0.0, 0.0]), n)
            };
            out.push([end(run.a, 1.0), end(run.b, -1.0)]);
            at.entry(run.a).or_default().push((i, 0));
            at.entry(run.b).or_default().push((i, 1));
        }
        for here in at.values().filter(|l| l.len() > 1) {
            let (x, n) = { let e = &out[here[0].0][here[0].1]; (e.way, e.n) };
            let y = cross(&n, &x);
            let mut round: Vec<(f64, (usize, usize))> = here.iter().map(|k| (atan2(dot(&out[k.0][k.1].way, &y), dot(&out[k.0][k.1].way, &x)), *k)).collect();
            round.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let count = round.len();
            let half = |k: usize| {
                let to = if k + 1 == count { round[0].0 + 2.0 * PI } else { round[k + 1].0 };
                (to - round[k].0) / 2.0
            };
            for k in 0..count {
                let (i, e) = round[k].1;
                out[i][e].halves = Some([half(k), half((k + count - 1) % count)]);
            }
        }
        out
    }
}

/// A network's strips, and what can be said of them.
struct Laid {
    strips: Vec<Strip>,
    closed_up: usize,
}

/// The strips of all `legs`, or why they can't be built.
fn lay(t: &mut Trace<'_>, legs: &[Leg]) -> Result<Laid, String> {
    let size = t.size;
    let mut legs = legs.to_vec();
    let mut closed_up = 0;
    let (runs, ends) = loop {
        let mut runs: Vec<(u32, usize)> = vec![];
        for l in &legs {
            runs.extend(t.leg(l.a, l.b).map_err(|w| format!("line {}: {w}", l.line))?.into_iter().map(|r| (l.line, r)));
        }
        let ends = t.ends(&runs);
        // A leg both of whose corners turn the same way and take more of its ink than there is of it: the strips beyond them would meet.
        let short = runs.iter().zip(&ends).find(|((_, r), [a, b])| {
            let taken = |x: usize| if a.halves.is_some() && b.halves.is_some() { let (p, q) = (a.setback(x, size.ink / 2.0), b.setback(1 - x, size.ink / 2.0)); if p > 0.0 && q > 0.0 { p + q } else { 0.0 } } else { 0.0 };
            taken(0).max(taken(1)) > t.runs[*r].len + 1e-9
        });
        let Some(((line, r), _)) = short.filter(|_| !size.opaque) else { break (runs, ends) };
        let run = &t.runs[*r];
        let known = |p: u32| legs.iter().filter(|l| l.a == p || l.b == p).count();
        let (a, b) = (known(run.a), known(run.b));
        if run.len > 2.0 * size.ink || a == 0 || b == 0 {
            let (p, q) = (&t.points[run.a as usize], &t.points[run.b as usize]);
            return Err(format!(
                "line {line} turns twice within {} ft, from {} to {}, too short a way for ink {} ft wide: the lines beyond would be inked over each other. Move those points apart, or make the ink narrower",
                feet(run.len), at3(p), at3(q), feet(size.ink)
            ));
        }
        let (stays, goes) = if b > a { (run.b, run.a) } else { (run.a, run.b) };
        closed_up += 1;
        let mut met = HashSet::new();
        legs.iter_mut().for_each(|l| [&mut l.a, &mut l.b].into_iter().filter(|p| **p == goes).for_each(|p| *p = stays));
        legs.retain(|l| l.a != l.b && met.insert(pair(l.a, l.b)));
    };
    let mut strips = vec![];
    for ((line, r), ends) in runs.iter().zip(&ends) {
        let run = &t.runs[*r];
        let mut pieces = run.uncut.get_or_init(|| run.pieces(t.skin, size.half)).clone();
        for (e, end) in ends.iter().enumerate() {
            let p = &t.points[if e == 0 { run.a } else { run.b } as usize];
            let (reach, cuts) = (end.reach(run, p, e == 0, size.half), end.cuts(p, size.ink));
            for x in pieces.iter_mut().filter(|x| if e == 0 { x.lo <= reach } else { x.hi >= run.len - reach }) {
                for k in &cuts {
                    if !x.poly.is_empty() {
                        x.poly = cut(&x.poly, k);
                    }
                }
            }
        }
        pieces.retain(|x| !x.poly.is_empty() && area(&x.poly) > 1e-10);
        strips.push(Strip { line: *line, run: *r, pieces });
    }
    if !size.opaque {
        if let Some((a, b, p)) = inked_twice(t, &strips) {
            let which = if a == b { format!("line {a} comes so near to itself, or to its mirror image, at {}", at3(&p)) } else { format!("lines {} and {} come so near to each other at {}", a.min(b), a.max(b), at3(&p)) };
            return Err(format!("{which} that their ink would lie on ink and show darker. Move them apart, let them meet in one point, or make the ink narrower or opaque"));
        }
    }
    Ok(Laid { strips, closed_up })
}

/// Two lines whose ink lies on each other's by more than is let pass, and where.
fn inked_twice(t: &Trace<'_>, strips: &[Strip]) -> Option<(u32, u32, Vec3)> {
    let mut on: BTreeMap<u32, Vec<(usize, Vec<Corner>)>> = BTreeMap::new();
    for (i, s) in strips.iter().enumerate() {
        let run = &t.runs[s.run];
        let (c, half) = (dot(&run.o, &run.m), t.size.ink / 2.0);
        for x in &s.pieces {
            let ink = cut(&x.poly, &Half { q: run.m, c: c - half });
            let ink = if ink.is_empty() { ink } else { cut(&ink, &Half { q: scale(&run.m, -1.0), c: -c - half }) };
            if !ink.is_empty() {
                on.entry(x.tri).or_default().push((i, ink));
            }
        }
    }
    let mut shared: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    for (tri, inks) in &on {
        let n = &t.skin.tri(*tri).n;
        let boxes = Boxes::new(inks.iter().map(|x| boxed(&x.1.iter().map(|c| c.0).collect::<Vec<_>>())).collect());
        for (k, (i, a)) in inks.iter().enumerate() {
            for (j, b) in boxes.near(&boxes.of[k]).into_iter().filter(|o| *o as usize > k).map(|o| &inks[o as usize]) {
                let mut both = a.clone();
                for e in 0..b.len() {
                    let (p, q) = (&b[e].0, &b[(e + 1) % b.len()].0);
                    if let Some(inward) = unit_div_over(&cross(n, &sub(q, p)), length(&cross(n, &sub(q, p))), 1e-9).filter(|_| !both.is_empty()) {
                        both = cut(&both, &Half::through(p, inward));
                    }
                }
                if both.is_empty() {
                    continue;
                }
                let sum = shared.entry(((*i).min(*j), (*i).max(*j))).or_default();
                *sum += area(&both);
                if *sum > TWICE_FT2 {
                    return Some((strips[*i].line, strips[*j].line, both[0].0));
                }
            }
        }
    }
    None
}

// ------------------------------------------------------------------ the faces

/// A flat piece of a strip by its corners' numbers, counterclockwise from outside.
struct Flat {
    ids: Vec<u32>,
    n: Vec3,
    strip: usize,
}

/// `ids` without spikes and doubled corners; None when nothing is left, or a corner comes twice.
fn tidy(mut ids: Vec<u32>) -> Option<Vec<u32>> {
    loop {
        let n = ids.len();
        if n < 3 {
            return None;
        }
        if let Some(k) = (0..n).find(|k| ids[*k] == ids[(k + 1) % n]) {
            ids.remove(k);
        } else if let Some(k) = (0..n).find(|k| ids[*k] == ids[(k + 2) % n]) {
            let (a, b) = ((k + 1) % n, (k + 2) % n);
            ids.remove(a.max(b));
            ids.remove(a.min(b));
        } else {
            break;
        }
    }
    let mut met = HashSet::new();
    ids.iter().all(|i| met.insert(*i)).then_some(ids)
}

fn convex(ids: &[u32], n: &Vec3, at: &[Vec3]) -> bool {
    (0..ids.len()).all(|k| {
        let [a, b, c] = [0, 1, 2].map(|j| &at[ids[(k + j) % ids.len()] as usize]);
        let (u, v) = (sub(b, a), sub(c, b));
        dot(&cross(&u, &v), n) >= -1e-5 * length(&u) * length(&v)
    })
}

/// Two pieces that share the side u v (as `a` has it) as one.
fn joined(a: &[u32], b: &[u32], u: u32, v: u32) -> Option<Vec<u32>> {
    let from = |ids: &[u32], x: u32| ids.iter().position(|i| *i == x).map(|k| [&ids[k..], &ids[..k]].concat());
    let (mut out, rest) = (from(a, v)?, from(b, u)?);
    out.extend(rest.get(1..rest.len().max(1) - 1)?);
    tidy(out)
}

fn sides(ids: &[u32]) -> impl Iterator<Item = (u32, u32)> + '_ {
    (0..ids.len()).map(|k| (ids[k], ids[(k + 1) % ids.len()]))
}

/// The pieces of each strip that lie in one plane, side by side, made one wherever that is convex.
fn merge_flats(flats: Vec<Flat>, at: &[Vec3]) -> Vec<Flat> {
    let mut flats: Vec<Option<Flat>> = flats.into_iter().map(Some).collect();
    let mut by_side: HashMap<(usize, u32, u32), usize> = HashMap::new();
    for (i, f) in flats.iter().enumerate() {
        f.iter().for_each(|f| sides(&f.ids).for_each(|(u, v)| {
            by_side.insert((f.strip, u, v), i);
        }));
    }
    for i in 0..flats.len() {
        while let Some(f) = &flats[i] {
            let found = sides(&f.ids).find_map(|(u, v)| {
                let j = *by_side.get(&(f.strip, v, u))?;
                let o = flats[j].as_ref().filter(|_| j != i)?;
                let flat = dot(&f.n, &o.n) > 1.0 - 1e-7 && o.ids.iter().all(|x| dot(&sub(&at[*x as usize], &at[u as usize]), &f.n).abs() <= JOIN_FT);
                let ids = Some(o).filter(|_| flat).and_then(|o| joined(&f.ids, &o.ids, u, v))?;
                convex(&ids, &f.n, at).then_some((j, ids))
            });
            let Some((j, ids)) = found else { break };
            let (n, strip) = (f.n, f.strip);
            sides(&ids).for_each(|(u, v)| {
                by_side.insert((strip, u, v), i);
            });
            flats[j] = None;
            flats[i] = Some(Flat { ids, n, strip });
        }
    }
    flats.into_iter().flatten().collect()
}

/// Corners taken out that lie on a straight side of every piece that has them, lifted: nothing changes to look at.
fn drop_straight(flats: &mut [Flat], at: &[Vec3]) {
    let mut has: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (i, f) in flats.iter().enumerate() {
        f.ids.iter().for_each(|v| has.entry(*v).or_default().push(i));
    }
    for (v, users) in has {
        let straight = users.iter().all(|i| {
            let ids = &flats[*i].ids;
            let Some(k) = ids.iter().position(|x| *x == v).filter(|_| ids.len() > 3) else { return false };
            let n = ids.len();
            let (a, b) = (&at[ids[(k + n - 1) % n] as usize], &at[ids[(k + 1) % n] as usize]);
            off_segment(&at[v as usize], a, b) <= 2e-5
        });
        if straight {
            users.iter().for_each(|i| flats[*i].ids.retain(|x| *x != v));
        }
    }
}

/// The strips as the faces of one part, on the palette slot and in the look of `attr`.
fn faces_of(t: &Trace<'_>, laid: &Laid, bar: &Bar, attr: &[u8]) -> Arc<Mesh> {
    let mut weld = Weld::new(JOIN_FT);
    let mut lifted: Vec<Vec3> = vec![];
    let mut uv: HashMap<(usize, u32), Vec2> = HashMap::new();
    let mut flats: Vec<Flat> = vec![];
    for (i, s) in laid.strips.iter().enumerate() {
        let run = &t.runs[s.run];
        for x in &s.pieces {
            let mut ids = vec![];
            for (p, _) in &x.poly {
                let v = weld.id(p);
                if v as usize == lifted.len() {
                    lifted.push(add(p, &t.skin.lift(p, x.tri)));
                }
                uv.entry((i, v)).or_insert_with(|| bar.uv(run.along(p, x.lo, x.hi) / (2.0 * t.size.half), dot(&sub(p, &run.o), &run.m) / t.size.ink));
                ids.push(v);
            }
            if let Some(ids) = tidy(ids) {
                flats.push(Flat { ids, n: t.skin.tri(x.tri).n, strip: i });
            }
        }
    }
    let mut flats = merge_flats(flats, &weld.points);
    drop_straight(&mut flats, &lifted);
    let mut out = MeshBuilder::new(2 * flats.len(), flats.len());
    for f in &flats {
        let p: Vec<Vec3> = f.ids.iter().map(|v| lifted[*v as usize]).collect();
        // The normal of the corners as they are now. In a hollow narrower than the lift a piece turns over: the strips beside it have met
        // above it, and it is left out.
        let near: Vec<Vec3> = p.iter().map(|x| sub(x, &p[0])).collect();
        let Some(n) = unit(&newell(&near)) else { continue };
        if dot(&n, &f.n) < 0.2 {
            continue;
        }
        let count = p.len();
        let twice = |a: usize, b: usize, c: usize| dot(&cross(&sub(&p[b], &p[a]), &sub(&p[c], &p[a])), &n);
        // The fan whose smallest triangle is largest: corners may lie in a straight side.
        let least = |s: usize| (1..count - 1).fold(f64::INFINITY, |l, k| l.min(twice(s, (s + k) % count, (s + k + 1) % count)));
        let start = (1..count).fold(0, |b, s| if least(s) > least(b) + 1e-12 { s } else { b });
        let fan: Vec<[usize; 3]> = (1..count - 1).map(|k| [start, (start + k) % count, (start + k + 1) % count]).filter(|x| twice(x[0], x[1], x[2]) > 1e-12).collect();
        let first = out.faces();
        // Clockwise from outside, as the game has them; a quad is corners 0 1 2 and 2 3 0.
        let mut k = 0;
        while k < fan.len() {
            let [a, b, c] = fan[k];
            let corners = match fan.get(k + 1).filter(|x| x[1] == c) {
                Some([_, _, d]) => vec![a, *d, c, c, b, a],
                None => vec![a, c, b],
            };
            for i in &corners {
                out.corner(p[*i], n, uv.get(&(f.strip, f.ids[*i])).copied().unwrap_or([0.0, 0.5]).map(fround), &[0]);
            }
            let two = corners.len() / 3;
            out.face(two as u8, attr, &[], None);
            k += two;
        }
        if out.faces() > first + 1 {
            out.one_face(first..out.faces());
        }
    }
    out.finish(None)
}

// ------------------------------------------------------------------ the bar

/// The picture every strip shows: a band of ink on clear, across the strip.
#[derive(Clone)]
struct Bar {
    /// None: to be made.
    id: Option<Text>,
    slot: u8,
    /// The ink lies along u, so v goes across it.
    across_v: bool,
    /// The ink's middle, and its width, as shares of the picture.
    middle: f64,
    ink: f64,
    /// Drydock's own, with so many rows: it is drawn anew when wider ink needs more.
    rows: Option<u32>,
}

impl Bar {
    fn new() -> Bar {
        Bar { id: None, slot: 0, across_v: true, middle: 0.5, ink: 0.5, rows: None }
    }

    /// Half the strip's width in widths of the ink: 1, so that a quarter of the strip is clear on each side, or what the picture has.
    fn half_inks(&self) -> f64 {
        (self.middle.min(1.0 - self.middle) / self.ink).min(1.0)
    }

    /// `along` in strip widths, `aside` from the middle line in ink widths.
    fn uv(&self, along: f64, aside: f64) -> Vec2 {
        let across = self.middle + aside * self.ink;
        if self.across_v { [along, across] } else { [across, along] }
    }

    /// Reads a picture as a bar: two tones, one of them clear, all rows or all columns of one tone, the ink in one band.
    fn read(img: &Image) -> Option<Bar> {
        let (w, h) = (img.width as usize, img.height as usize);
        let px = img.data.as_chunks::<4>().0;
        let tone = |x: usize, y: usize| Some(px[y * w + x]).filter(|p| p[3] != 0);
        let ink = px.iter().find(|p| p[3] != 0)?;
        if ink[3] < 128 || px.iter().any(|p| p[3] != 0 && p != ink) {
            return None;
        }
        let rows = (0..h).all(|y| (1..w).all(|x| tone(x, y) == tone(0, y)));
        if !rows && !(0..w).all(|x| (1..h).all(|y| tone(x, y) == tone(x, 0))) {
            return None;
        }
        let inked: Vec<bool> = if rows { (0..h).map(|y| tone(0, y).is_some()).collect() } else { (0..w).map(|x| tone(x, 0).is_some()).collect() };
        let n = inked.len();
        let (from, to) = (inked.iter().position(|x| *x)?, inked.iter().rposition(|x| *x)? + 1);
        if to - from == n || !inked[from..to].iter().all(|x| *x) {
            return None;
        }
        let (middle, wide) = ((from + to) as f64 / 2.0 / n as f64, (to - from) as f64 / n as f64);
        let own = rows && w == 1 && n % 4 == 0 && from == n / 4 && to == n * 3 / 4 && ink[..3] == [255; 3];
        // v goes up, rows go down.
        Some(Bar { id: None, slot: 0, across_v: rows, middle: if rows { 1.0 - middle } else { middle }, ink: wide, rows: own.then_some(n as u32) }).filter(|b| b.half_inks() > 0.0)
    }

    /// The rows ink this wide asks for: twice its texels at boarding distance, in the middle half.
    fn rows_for(ink_ft: f64) -> u32 {
        4 * clamp((ink_ft * target_px_per_ft(BOARDING_FT) - 1e-9).ceil(), 1.0, 512.0) as u32
    }

    /// Drydock's own, as a PNG: white on clear, 1 px along.
    fn draw(rows: u32) -> Result<Vec<u8>, SohError> {
        let mut img = Image::new(1.0, f64::from(rows), None)?;
        for (y, px) in img.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let y = y as u32;
            *px = if y >= rows / 4 && y < rows * 3 / 4 { [255; 4] } else { [255, 255, 255, 0] };
        }
        img.to_png(&PngOptions { depth: Some(Depth::One), ..PngOptions::default() })
    }
}

/// The bar that texture `id` is, when it has a slot to itself.
fn bar_of(d: &Design, entry: &SurfaceEntry, id: &Text) -> Option<Bar> {
    let t = entry.textures.iter().find(|t| t.id == *id)?;
    let slots = &d.head.header.slots;
    let place = t.place.as_ref().filter(|p| p.rect.is_none() && !place_is_stale(t, slots))?;
    let png = slots.get(usize::from(place.slot)).filter(|s| has_image(s))?.image.as_ref()?;
    // No bar is a large picture: those aren't unpacked for it.
    let [w, h] = png_size(&png.png.bytes).ok()?;
    if w * h > 262_144.0 {
        return None;
    }
    let bar = Bar::read(&Image::from_png(&png.png.bytes).ok()?)?;
    // Only what stands for its slot may be drawn anew there: another has a source of its own.
    Some(Bar { id: Some(id.clone()), slot: place.slot as u8, rows: bar.rows.filter(|_| matches!(t.source, TextureSource::Slot(_))), ..bar })
}

/// The bar for a network: its own, else one that another network shows, else the design's own when it has exactly one, else a new one.
fn find_bar(d: &Design, entry: &SurfaceEntry, over: &BTreeSet<PartId>, own: Option<&Text>) -> Result<Bar, SohError> {
    let others = entry.lines.iter().flat_map(|l| l.values()).map(|l| &l.bar);
    if let Some(b) = own.into_iter().chain(others).find_map(|id| bar_of(d, entry, id)) {
        return Ok(b);
    }
    let mut slots: BTreeSet<u16> = BTreeSet::new();
    for m in d.parts.iter().filter(|p| over.contains(&p.id)).filter_map(|p| part_faces(p)) {
        for b in 0..m.attrs.blocks() {
            slots.insert(decode_face_attr(m.attrs.block(b))?.tex_index.unwrap_or(0).into());
        }
    }
    let on = |s: &u16| entry.textures.iter().find(|t| t.place.as_ref().is_some_and(|p| p.slot == *s && p.rect.is_none()));
    let mut found: Vec<Bar> = slots.iter().filter_map(on).filter_map(|t| bar_of(d, entry, &t.id)).collect();
    Ok(found.pop().filter(|_| found.is_empty()).unwrap_or_else(Bar::new))
}

/// A strip face's look: the network's color over the bar's own, at its opacity. Just under 1 it is still drawn after the solid faces.
fn look_of(net: &LineNetwork, slot: u8) -> Vec<u8> {
    let [r, g, b] = net.color.map(|x| u16::from(x) * 257);
    encode_face_attr(&FaceAttr { tex_index: Some(slot), opacity: Some(net.opacity.min(MARKING_OPACITY) as f32), paint: Some(QColor { spec: 1, a: 0xffff, r, g, b, pad: 0 }), ..FaceAttr::default() })
}

// ------------------------------------------------------------------ a network's points and lines

/// A point put on the skin; one near the mirror plane on that too, or the two sides would run beside each other there.
fn on_skin(skin: &Skin, p: &Vec3, mirror: Option<(Axis, f64)>, touch: f64) -> Result<Vec3, String> {
    let near = mirror.map(|(axis, at)| (axis as usize, at)).filter(|(k, at)| (p[*k] - at).abs() <= 2.0 * touch);
    let mut p = *p;
    if let Some((k, at)) = near {
        p[k] = at;
    }
    let Some((t, _)) = skin.nearest(&p, None, ONTO_SKIN_FT) else {
        return Err(format!("the point {} isn't on the hull: no Hull or Mesh face is within {ONTO_SKIN_FT} ft of it", at3(&p)));
    };
    let mut on = closest_on_tri(&p, &skin.tri(t).p);
    if let Some((k, at)) = near {
        on[k] = at;
    }
    Ok(on)
}

/// What is given, as points and runs over them: a point given twice is one, and edges chain where they meet two by two without a bend.
fn runs_of(lines: &LineInput) -> Result<(Vec<Vec3>, Vec<Vec<u32>>), String> {
    let mut weld = Weld::new(1e-3);
    let mut out: Vec<Vec<u32>> = vec![];
    match lines {
        LineInput::Points(runs) => {
            for l in runs {
                let mut run: Vec<u32> = l.iter().map(|p| weld.id(p)).collect();
                run.dedup();
                if run.len() < 2 {
                    return Err(format!("a line needs two points apart, and one has all of its at {}", l.first().map_or(String::new(), at3)));
                }
                out.push(run);
            }
        }
        LineInput::Edges(edges) => {
            let mut met = HashSet::new();
            let mut of: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
            for [a, b] in edges {
                let (a, b) = (weld.id(a), weld.id(b));
                if a != b && met.insert(pair(a, b)) {
                    of.entry(a).or_default().push(b);
                    of.entry(b).or_default().push(a);
                }
            }
            if met.is_empty() {
                return Err("the edges have no length".to_owned());
            }
            let at = |i: u32| weld.points[i as usize];
            let on = |from: u32, i: u32| match of.get(&i).map(|l| &l[..]) {
                Some([x, y]) if from == *x || from == *y => {
                    let next = if from == *x { *y } else { *x };
                    let (u, v) = (unit(&sub(&at(i), &at(from)))?, unit(&sub(&at(next), &at(i)))?);
                    (dot(&u, &v) > CHAIN_COS).then_some(next)
                }
                _ => None,
            };
            let mut chain = |a: u32, b: u32, met: &mut HashSet<(u32, u32)>| {
                if !met.remove(&pair(a, b)) {
                    return;
                }
                let mut run = vec![a, b];
                while let Some(next) = on(run[run.len() - 2], run[run.len() - 1]).filter(|n| met.remove(&pair(run[run.len() - 1], *n))) {
                    run.push(next);
                }
                out.push(run);
            };
            // From where a chain starts first; then what is left is rings.
            for ends in [true, false] {
                for (a, l) in &of {
                    for b in l {
                        if !ends || on(*b, *a).is_none() {
                            chain(*a, *b, &mut met);
                        }
                    }
                }
            }
        }
    }
    Ok((weld.points, out))
}

/// Without points that no line has. True when that numbers them anew.
fn drop_unused(net: &mut LineNetwork) -> bool {
    let used: BTreeSet<u32> = net.lines.iter().flatten().copied().collect();
    if used.len() == net.points.len() {
        return false;
    }
    let to: HashMap<u32, u32> = used.iter().enumerate().map(|(k, i)| (*i, k as u32)).collect();
    net.points = used.iter().map(|i| net.points[*i as usize]).collect();
    net.lines.iter_mut().flatten().for_each(|i| *i = to.get(i).copied().unwrap_or(0));
    true
}

/// Points of different lines, or a line's two ends, as one where they touch.
fn weld_points(net: &mut LineNetwork, touch: f64) {
    let mut lines: Vec<BTreeSet<u32>> = vec![BTreeSet::new(); net.points.len()];
    net.lines.iter().enumerate().for_each(|(k, l)| l.iter().for_each(|i| {
        lines[*i as usize].insert(k as u32);
    }));
    let ends: HashSet<u32> = net.lines.iter().flat_map(|l| [l[0], l[l.len() - 1]]).collect();
    let beside: HashSet<(u32, u32)> = net.lines.iter().flat_map(|l| l.windows(2).map(|w| pair(w[0], w[1]))).collect();
    let mut weld = Weld::new(touch);
    let mut of: Vec<u32> = vec![];
    let mut to: Vec<u32> = (0..net.points.len() as u32).collect();
    for i in 0..net.points.len() as u32 {
        let p = net.points[i as usize];
        let one = weld.find(&p).map(|w| of[w as usize]).filter(|j| {
            !beside.contains(&pair(i, *j)) && (lines[i as usize].is_disjoint(&lines[*j as usize]) || ends.contains(&i) && ends.contains(j))
        });
        match one {
            Some(j) => to[i as usize] = j,
            None => {
                if weld.id(&p) as usize == of.len() {
                    of.push(i);
                }
            }
        }
    }
    for l in &mut net.lines {
        l.iter_mut().for_each(|i| *i = to[*i as usize]);
        l.dedup();
    }
    net.lines.retain(|l| l.len() > 1);
}

/// Points put in where lines touch or cross, on both sides alike. A line that can't be laid is passed over: `lay` says why.
fn meet_lines<'s>(net: &mut LineNetwork, on: impl Into<On<'s>>, size: Size) {
    let on = on.into();
    let (touch, plane) = (size.touch(), net.mirror);
    let mirrored = |p: &Vec3, far: bool| {
        let mut p = *p;
        if let Some((axis, at)) = plane.filter(|_| far) {
            p[axis as usize] = 2.0 * at - p[axis as usize];
        }
        p
    };
    for _ in 0..6 {
        let both = both(net);
        let mut t = Trace::new(on, size, both.points.clone());
        // Each leg's steps, with how far along the leg they are.
        let mut steps: Vec<(usize, Vec3, Vec3, f64)> = vec![];
        let mut long = vec![0.0; both.legs.len()];
        for (i, l) in both.legs.iter().enumerate() {
            for r in t.leg(l.a, l.b).unwrap_or_default() {
                let run = &t.runs[r];
                steps.extend(run.steps.iter().filter(|x| x.at > -1e-9 && x.at < run.len - 1e-9).map(|x| (i, x.a, x.b, long[i] + x.at)));
                long[i] += run.len;
            }
        }
        let tree = Boxes::new(steps.iter().map(|x| boxed(&[x.1, x.2])).collect());
        let mut lines_at: Vec<Vec<(u32, bool)>> = vec![vec![]; both.points.len()];
        both.legs.iter().for_each(|l| [l.a, l.b].iter().for_each(|p| lines_at[*p as usize].push((l.line, l.far))));
        // By a leg of the record: how far from its first point, and the point's number.
        let mut put: BTreeMap<(u32, u32), Vec<(f64, u32)>> = BTreeMap::new();
        let mut points = net.points.clone();
        let first_new = points.len() as u32;
        let mut in_leg = |leg: usize, at: f64, i: u32| {
            let (share, leg) = (at / long[leg].max(1e-12), &both.legs[leg]);
            put.entry(pair(leg.own[0], leg.own[1])).or_default().push((if leg.own[0] < leg.own[1] { share } else { 1.0 - share }, i));
        };
        let new_point = |points: &mut Vec<Vec3>, p: Vec3| {
            let known = (first_new..points.len() as u32).find(|i| distance(&points[*i as usize], &p) <= touch);
            known.unwrap_or_else(|| {
                points.push(p);
                points.len() as u32 - 1
            })
        };
        // A point on another line.
        let mut touched: HashSet<(u32, usize)> = HashSet::new();
        for (i, p) in t.points[..both.points.len()].iter().enumerate().filter(|(i, _)| !lines_at[*i].is_empty()) {
            let mut best: BTreeMap<usize, (f64, f64, Vec3)> = BTreeMap::new();
            for s in tree.near(&grown(&boxed(&[*p]), touch)) {
                let (leg, a, b, at) = &steps[s as usize];
                let share = share_on(p, a, b);
                let on = lerp(a, b, share);
                let d = distance(p, &on);
                if d <= touch && best.get(leg).is_none_or(|x| d < x.0) {
                    best.insert(*leg, (d, at + share * distance(a, b), on));
                }
            }
            for (leg, (_, at, on)) in best {
                let l = &both.legs[leg];
                let own_line = lines_at[i].contains(&(l.line, l.far));
                if l.a == i as u32 || l.b == i as u32 || at <= touch || at >= long[leg] - touch || own_line && lines_at[i].len() > 1 {
                    continue;
                }
                let (own, far) = both.of[i];
                points[own as usize] = mirrored(&on, far);
                let here = if far == l.far || mirrored(&on, true) == on { own } else { new_point(&mut points, mirrored(&on, l.far)) };
                in_leg(leg, at, here);
                touched.insert((i as u32, leg));
            }
        }
        // Two lines across each other.
        for (k, (i, a, b, at)) in steps.iter().enumerate() {
            for o in tree.near(&grown(&boxed(&[*a, *b]), 2.0 * JOIN_FT)) {
                let (j, c, e, from) = &steps[o as usize];
                let (l, m) = (&both.legs[*i], &both.legs[*j]);
                if o as usize <= k || i == j || l.a == m.a || l.a == m.b || l.b == m.a || l.b == m.b {
                    continue;
                }
                let x = segment_distance(a, b, c, e);
                let (s, r) = (at + x.s * distance(a, b), from + x.t * distance(c, e));
                let at_end = s <= touch || s >= long[*i] - touch || r <= touch || r >= long[*j] - touch;
                if !(x.d <= 2.0 * JOIN_FT) || at_end || [l.a, l.b].iter().any(|p| touched.contains(&(*p, *j))) || [m.a, m.b].iter().any(|p| touched.contains(&(*p, *i))) {
                    continue;
                }
                let p = lerp(a, b, x.s);
                let here = new_point(&mut points, mirrored(&p, l.far));
                in_leg(*i, s, here);
                let there = if l.far == m.far { here } else { new_point(&mut points, mirrored(&p, m.far)) };
                in_leg(*j, r, there);
            }
        }
        if put.is_empty() {
            return;
        }
        put.values_mut().for_each(|l| {
            l.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            l.dedup_by_key(|x| x.1);
        });
        net.points = points;
        for l in &mut net.lines {
            let mut out = vec![l[0]];
            for w in l.windows(2) {
                let between = put.get(&pair(w[0], w[1])).into_iter().flatten().map(|x| x.1);
                if w[0] < w[1] { out.extend(between) } else { out.extend(between.rev()) }
                out.push(w[1]);
            }
            out.dedup();
            *l = out;
        }
        weld_points(net, touch);
        drop_unused(net);
    }
}

// ------------------------------------------------------------------ the edits' own work

/// How long the hull is: the longest side of the box round its Hull parts, or round its Mesh parts where it has none.
fn hull_length(d: &Design) -> f64 {
    let of = |ty: u8| {
        let boxes: Vec<Vec3> = d.parts.iter().filter(|p| p.ty == ty).filter_map(|p| box_of(part_faces(p)?.shape.pos.view().iter())).flat_map(|b| [b.min, b.max]).collect();
        box_of(&boxes).map(|b| (0..3).fold(0.0_f64, |l, k| l.max(b.max[k] - b.min[k])))
    };
    of(HULL).or_else(|| of(MESH)).unwrap_or(0.0)
}

fn default_ink(d: &Design) -> f64 {
    clamp(hull_length(d) * INK_SHARE, INK_RANGE_FT[0], INK_RANGE_FT[1])
}

/// The box of what a network's lines may run over: they bulge past their points.
fn room(net: &LineNetwork) -> Bounds {
    let b = boxed(&net.both_sides().0);
    let across = distance(&b.min, &b.max);
    grown(&b, if across.is_finite() { across + 5.0 } else { 5.0 })
}

/// A network drafted from what a caller gave, before anything is built.
struct Draft {
    net: LineNetwork,
    /// The part whose network it goes on with.
    onto: Option<PartId>,
    /// How many of its lines were there before.
    old_lines: usize,
    bar: Bar,
    skin: Arc<Skin>,
    notes: Vec<String>,
}

impl Draft {
    fn size(&self) -> Size {
        Size::of(&self.net, &self.bar)
    }
}

/// Whether a look says nothing else than a network has.
fn same_look(o: &LineLook, l: &LineNetwork) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-6 * b.abs().max(1e-3);
    o.ink_ft.is_none_or(|x| near(x, l.ink_ft)) && o.opacity.is_none_or(|x| near(x, l.opacity)) && o.color.is_none_or(|x| x == l.color)
}

fn faces_count(d: &Design, id: PartId) -> u32 {
    d.parts.held(id).and_then(|p| part_faces(p)).map_or(0, |m| m.faces())
}

const CUT_BY_HAND: &str = "its strips were changed by hand since Drydock built them, and building them again would lose that. Edit it with rebuild: true first if that is what you want";

/// What a preview keeps for the next one on the same design: the skin of all the hull, what was traced on it, and the bars it read.
struct Before {
    rev: Rev,
    over: Arc<BTreeSet<PartId>>,
    skin: Arc<Skin>,
    memo: Mutex<Memo>,
    /// By the bar a network names, for one list of textures and networks.
    bars: Mutex<(Option<Arc<SurfaceEntry>>, Vec<(Option<Text>, Bar)>)>,
}

impl Before {
    fn of(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Arc<Before>, SohError> {
        static LAST: Mutex<Option<Arc<Before>>> = Mutex::new(None);
        let over = overlays_kept(d, c)?;
        let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(b) = last.as_ref().filter(|b| b.rev == d.rev && b.over == over) {
            held(&b.memo).next();
            return Ok(b.clone());
        }
        // The one before goes first: two skins of a large hull need not be held at once.
        *last = None;
        let all = Bounds { min: [f64::NEG_INFINITY; 3], max: [f64::INFINITY; 3] };
        let made = Arc::new(Before { rev: d.rev, skin: Arc::new(Skin::of(d, &over, &all)), over, memo: Mutex::default(), bars: Mutex::default() });
        *last = Some(made.clone());
        Ok(made)
    }

    fn bar(&self, d: &Design, entry: &Arc<SurfaceEntry>, own: Option<&Text>) -> Result<Bar, SohError> {
        let mut bars = self.bars.lock().unwrap_or_else(PoisonError::into_inner);
        if bars.0.as_ref().is_none_or(|e| !Arc::ptr_eq(e, entry)) {
            *bars = (Some(entry.clone()), vec![]);
        }
        if let Some((_, b)) = bars.1.iter().find(|(id, _)| id.as_ref() == own) {
            return Ok(b.clone());
        }
        let bar = find_bar(d, entry, &self.over, own)?;
        bars.1.push((own.cloned(), bar.clone()));
        Ok(bar)
    }
}

/// `old` with only the lines that those of `new` may come near: where the box round a leg of the one, as far as the hull may bulge under
/// it, meets that of a leg of the other, on either side of the ship. The rest can neither meet the new lines nor be inked over by them.
fn reached(old: &LineNetwork, new: &LineNetwork) -> LineNetwork {
    let around = |a: &Vec3, b: &Vec3| grown(&boxed(&[*a, *b]), distance(a, b) + 1.0);
    let (points, lines) = new.both_sides();
    let theirs: Vec<Bounds> = lines.iter().flat_map(|l| l.windows(2)).map(|w| around(&points[w[0] as usize], &points[w[1] as usize])).collect();
    let near = |l: &Vec<u32>| l.windows(2).any(|w| {
        let own = around(&old.points[w[0] as usize], &old.points[w[1] as usize]);
        theirs.iter().any(|b| meet(b, &own))
    });
    let mut out = LineNetwork { lines: old.lines.iter().filter(|l| near(l)).cloned().collect(), ..old.clone() };
    drop_unused(&mut out);
    out
}

/// The network that new lines make, alone or with one that is there: the one named, or one of the same look that they touch. With `before`
/// it is a preview's: what is kept there is used, and of a network only the lines the new ones reach are taken.
fn draft(d: &Arc<Design>, c: &Arc<Companion>, entry: &Arc<SurfaceEntry>, lines: &LineInput, o: &LineLook, join: Option<PartId>, before: Option<&Before>) -> Result<Draft, SohError> {
    let refuse = |why: String| refusal(ADD, &why);
    if unread_whole(c, "lines").is_some() {
        return Err(refuse("this design's record of panel lines was written by another version of Drydock and can't be read here, so it would be lost".to_owned()));
    }
    let over = before.map_or_else(|| overlays_kept(d, c), |b| Ok(b.over.clone()))?;
    let bar_for = |own: Option<&Text>| before.map_or_else(|| find_bar(d, entry, &over, own), |b| b.bar(d, entry, own));
    let (points, runs) = runs_of(lines).map_err(refuse)?;
    let networks = entry.lines.as_deref();
    let new = LineNetwork { points, lines: runs, ink_ft: o.ink_ft.unwrap_or_else(|| default_ink(d)), opacity: o.opacity.unwrap_or(DEFAULT_OPACITY), color: o.color.unwrap_or([0; 3]), bar: "".into(), mirror: o.mirror, faces: 0 };
    let with = |old: &LineNetwork, bar: Bar| -> Result<Draft, String> {
        let mut net = old.clone();
        let from = net.points.len() as u32;
        net.points.extend_from_slice(&new.points);
        net.lines.extend(new.lines.iter().map(|l| l.iter().map(|i| i + from).collect()));
        let skin = before.map_or_else(|| Arc::new(Skin::of(d, &over, &room(&net))), |b| b.skin.clone());
        let size = Size::of(&net, &bar);
        for p in &mut net.points[from as usize..] {
            *p = on_skin(&skin, p, net.mirror, size.touch())?;
        }
        weld_points(&mut net, size.touch());
        meet_lines(&mut net, On { skin: &skin, memo: before.map(|b| &b.memo) }, size);
        drop_unused(&mut net);
        let old_lines = old.lines.len().min(net.lines.len());
        Ok(Draft { net, onto: None, old_lines, bar, skin, notes: vec![] })
    };
    if let Some(id) = join {
        let Some(old) = networks.and_then(|all| all.get(&id)) else {
            let known: Vec<String> = networks.into_iter().flat_map(|all| all.keys()).map(|k| k.to_string()).collect();
            return Err(refuse(format!("part {id} isn't a network of panel lines; {}", if known.is_empty() { "this design has none".to_owned() } else { format!("those are parts {}", known.join(", ")) })));
        };
        if !same_look(o, old) || o.mirror.is_some_and(|m| Some(m) != old.mirror) {
            return Err(refuse(format!("lines that join part {id} take its look and its mirror plane. Leave inkFt, opacity, color and mirror out, or leave join out for a network of their own")));
        }
        if faces_count(d, id) != old.faces {
            return Err(refuse(format!("part {id} can't take them: {CUT_BY_HAND}")));
        }
        let bar = bar_for(Some(&old.bar))?;
        return Ok(Draft { onto: Some(id), ..with(old, bar).map_err(refuse)? });
    }
    let bar = bar_for(None)?;
    let alone = with(&LineNetwork { points: vec![], lines: vec![], ..new.clone() }, bar).map_err(refuse)?;
    for (id, old) in networks.into_iter().flatten() {
        let near = meet(&grown(&boxed(&alone.net.both_sides().0), 1.0), &room(old));
        if !near || old.mirror != o.mirror || !same_look(o, old) || faces_count(d, *id) != old.faces {
            continue;
        }
        let part = before.map(|_| reached(old, &alone.net));
        if part.as_ref().is_some_and(|p| p.lines.is_empty()) {
            continue;
        }
        let Ok(one) = with(part.as_ref().unwrap_or(old), bar_for(Some(&old.bar))?) else { continue };
        let (was, now) = one.net.lines.split_at(one.old_lines);
        let was: HashSet<u32> = was.iter().flatten().copied().collect();
        if now.iter().flatten().any(|i| was.contains(i)) {
            return Ok(Draft { onto: Some(*id), notes: vec![format!("The lines touch those of part {id} and have become part of them.")], ..one });
        }
    }
    Ok(alone)
}

/// A drafted network built: its part's faces, but for the slot of a bar that is still to be made.
fn build(what: &str, w: &Draft) -> Result<(Arc<Mesh>, Vec<String>), SohError> {
    let refuse = |why: &str| refusal(what, why);
    if w.net.points.len() > MAX_LINE_POINTS {
        return Err(refuse(&format!("they come to {} points; {MAX_LINE_POINTS} is the most one network has", w.net.points.len())));
    }
    let both = both(&w.net);
    let mut t = Trace::new(&*w.skin, w.size(), both.points);
    let laid = lay(&mut t, &both.legs).map_err(|why| refuse(&why))?;
    let mesh = faces_of(&t, &laid, &w.bar, &look_of(&w.net, w.bar.slot));
    if mesh.faces() == 0 {
        return Err(refuse("nothing of the lines lies on the hull"));
    }
    let mut notes = vec![];
    if laid.closed_up > 0 {
        notes.push(format!("{} within a strip's width of another at a corner {} built as one with it.", plural(laid.closed_up as f64, "point", "points"), if laid.closed_up == 1 { "was" } else { "were" }));
    }
    Ok((mesh, notes))
}

/// The parts of other networks that these lines run over, where ink on ink would show.
fn crossed(d: &Design, entry: &SurfaceEntry, w: &Draft) -> Vec<PartId> {
    let both = both(&w.net);
    let mut t = Trace::new(&*w.skin, w.size(), both.points);
    let mut out = vec![];
    for (id, o) in entry.lines.iter().flat_map(|l| l.iter()).filter(|(id, _)| Some(**id) != w.onto) {
        if o.color == w.net.color && o.opacity.min(w.net.opacity) >= MARKING_OPACITY {
            continue;
        }
        let around = grown(&boxed(&t.points), 1.0);
        let Some(m) = d.parts.held(*id).and_then(|p| part_faces(p)) else { continue };
        let strips = Skin::from(std::iter::once(m), &around);
        // A strip lies the gap over the skin, twice that at a sharp bend.
        let reach = MOST_LIFT * DECAL_OFFSET_FT + JOIN_FT;
        let over = both.legs.iter().any(|l| {
            let runs = t.leg(l.a, l.b).unwrap_or_default();
            runs.iter().flat_map(|r| t.runs[*r].steps.iter()).any(|x| {
                let n = &w.skin.tri(x.tri).n;
                let count = (x.long() / w.net.ink_ft.max(0.01)).ceil().clamp(1.0, 2000.0);
                let round = grown(&boxed(&[x.a, x.b]), reach);
                !strips.tree.near(&round).is_empty()
                    && (0..=count as u32).any(|k| {
                        let p = add_scaled(&lerp(&x.a, &x.b, f64::from(k) / count), n, DECAL_OFFSET_FT);
                        strips.round(&p, DECAL_OFFSET_FT / 3.0).iter().any(|(i, _)| dot(&strips.tri(*i).n, n) > 0.0)
                    })
            })
        });
        if over {
            out.push(*id);
        }
    }
    out
}

/// The state with a drafted network built in it, as one part.
fn put<'a>(what: &str, before: &State, entry: &Arc<SurfaceEntry>, mut w: Draft) -> Result<Made<'a>, SohError> {
    let (mut design, mut entry) = (before.design().clone(), entry.clone());
    // Drydock's own bar with too few rows for this ink is drawn anew where it is: every strip's v stays right.
    let rows = Bar::rows_for(w.net.ink_ft);
    if w.bar.id.is_some() && w.bar.rows.is_some_and(|r| r < rows) {
        let png = Bar::draw(rows)?;
        let slot = usize::from(w.bar.slot);
        let name = design.head.header.slots[slot].name.clone();
        design = with_slots(&design, |s| s[slot] = Slot { tex_lib_id: s[slot].tex_lib_id, image: Some(StoredPng::new(&png)), name })?;
        w.bar.rows = Some(rows);
    }
    let (mesh, more) = build(what, &w)?;
    let across = crossed(&design, &entry, &w);
    let (next, mut told, id) = match w.onto {
        Some(id) => {
            let (d, told) = replace_geometry(&design, id, &mesh, &ReplaceGeometryOpts::default())?;
            (d, told, id)
        }
        None => {
            let (d, told) = add_part_of_type(&design, &TypeOrName::Type(f64::from(DECAL)), &PartGeometry::Faces { faces: mesh.clone() }, None, &NewPartOptions::default())?;
            let id = told.ids.as_ref().and_then(|x| x.added.first().copied()).ok_or_else(|| SohError::arg("a new part without an id"))?;
            (d, told, id)
        }
    };
    design = next;
    let mut notes = vec![format!("Part {id} has {} of panel lines, ink {} ft wide, in {}.", plural(w.net.lines.len() as f64, "line", "lines"), feet(w.net.ink_ft), plural(f64::from(mesh.faces()), "face", "faces"))];
    notes.append(&mut w.notes);
    notes.extend(more);
    if !across.is_empty() {
        let ids: Vec<String> = across.iter().map(|i| i.to_string()).collect();
        notes.push(format!("They run over the lines of part {}, a network of its own: where ink lies on ink it looks darker. Give both the same look and mirror plane and they join.", ids.join(" and part ")));
    }
    let bar = match &w.bar.id {
        Some(id) => id.clone(),
        None => {
            let png = Bar::draw(rows)?;
            let source = ApplySource::Png { png, name: Some("Panel line bar".into()), file: None, repeats: Some(true), depth: Some(Depth::One), dither: None, original: None };
            let on = UvSelection { part: id, faces: FacesOrAll::All, state: None, include: Some(UvSelectionInclude::All), fault: None };
            let opts = ApplyTextureOptions { projection: Some(ApplyTextureOptionsProjection::Keep), ..ApplyTextureOptions::default() };
            let known: HashSet<Text> = entry.textures.iter().map(|t| t.id.clone()).collect();
            // It asks for a palette slot itself when none is free, and the runner makes room.
            let made = ApplyTexture::new(vec![on], source, opts)?.on(&design, &with_entry(before.companion(), &entry))?;
            design = made.design;
            entry = made.entry.unwrap_or(entry);
            told = merge_changes(&told, &ChangeEvent { notes: vec![], ..made.told });
            let bar = entry.textures.iter().find(|t| !known.contains(&t.id)).ok_or_else(|| SohError::arg("a new texture that isn't in the list"))?;
            if let Some(p) = &bar.place {
                notes.push(format!("Their picture, {} ({}), is on slot {}. All panel lines share it.", bar.name, bar.id, p.slot));
            }
            bar.id.clone()
        }
    };
    let net = LineNetwork { bar, faces: faces_count(&design, id), ..w.net };
    let entry = Arc::new(with_lines(&entry, id, Some(net)));
    Ok(recording_entry(Made::new(design, told.with_notes(notes)), Some(entry)))
}

/// addPanelLines(lines, opts?): panel lines through points on the hull, or along edges.
pub struct AddPanelLines {
    pub lines: LineInput,
    pub look: LineLook,
    pub join: Option<PartId>,
}

impl Op for AddPanelLines {
    fn label(&self) -> String {
        "Add panel lines".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, c) = (before.design(), before.companion());
        let entry = surface_of(d, c)?;
        let w = draft(d, c, &entry, &self.lines, &self.look, self.join, None)?;
        put(ADD, before, &entry, w)
    }
}

/// What editPanelLines changes.
#[derive(Clone, Default)]
pub struct LinesPatch {
    pub look: LineLook,
    /// Points by number, and where they go.
    pub moves: Vec<(u32, Vec3)>,
    /// Lines by number.
    pub remove: Vec<u32>,
    /// Strips that were cut by hand are built anew too.
    pub rebuild: bool,
}

/// editPanelLines(part, patch): a network's points, lines or look. Its strips are built anew from its points, on the hull as it is now.
pub struct EditPanelLines {
    pub part: PartId,
    pub patch: LinesPatch,
}

impl Op for EditPanelLines {
    fn label(&self) -> String {
        "Edit panel lines".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, c, id, p) = (before.design(), before.companion(), self.part, &self.patch);
        let refuse = |why: String| refusal(EDIT, &why);
        find_part(d, id)?;
        let entry = surface_of(d, c)?;
        let Some(old) = entry.lines.as_ref().and_then(|l| l.get(&id)) else {
            return Err(refuse(format!("part {id} has no record of panel lines: Drydock didn't draw it as such, or the record was lost")));
        };
        if faces_count(d, id) != old.faces && !p.rebuild {
            return Err(refuse(format!("part {id}: {CUT_BY_HAND}")));
        }
        let mut net = old.clone();
        net.ink_ft = p.look.ink_ft.unwrap_or(net.ink_ft);
        net.opacity = p.look.opacity.unwrap_or(net.opacity);
        net.color = p.look.color.unwrap_or(net.color);
        for (i, _) in &p.moves {
            if *i as usize >= net.points.len() {
                return Err(refuse(format!("there is no point {i}: part {id}'s points are numbered 0 to {}", net.points.len().max(1) - 1)));
            }
        }
        let gone: BTreeSet<u32> = p.remove.iter().copied().collect();
        if let Some(i) = gone.iter().find(|i| **i as usize >= net.lines.len()) {
            return Err(refuse(format!("there is no line {i}: part {id}'s lines are numbered 0 to {}", net.lines.len().max(1) - 1)));
        }
        let over = overlay_parts(d, c)?;
        let bar = find_bar(d, &entry, &over, Some(&net.bar))?;
        // Only the look: the strips stay where they are, unless ink that lay on ink unseen now shows.
        let stays = p.moves.is_empty() && gone.is_empty() && !p.rebuild && net.ink_ft == old.ink_ft && bar.id.as_ref() == Some(&old.bar);
        if stays && (old.opacity < MARKING_OPACITY || net.opacity >= MARKING_OPACITY) {
            let m = part_faces(find_part(d, id)?).ok_or_else(|| refuse(format!("part {id} has no faces")))?;
            let look = look_of(&net, bar.slot);
            let mut columns = Columns::of(m);
            columns.set_attrs((0..m.faces()).map(|f| (f, &look[..])));
            let made = write_mesh_faces(d, &[MeshFaces { part: id, state: None, faces: columns.finish(Some(m)) }])?;
            let entry = Arc::new(with_lines(&entry, id, Some(net)));
            return Ok(recording_entry(Made::new(made.design, made.change), Some(entry)));
        }
        net.lines = net.lines.into_iter().enumerate().filter(|(i, _)| !gone.contains(&(*i as u32))).map(|x| x.1).collect();
        if net.lines.is_empty() {
            let (design, told) = delete_part(d, id)?;
            return Ok(Made::new(design, told.with_notes([format!("Part {id} had no other lines, so it is gone.")])));
        }
        for (i, to) in &p.moves {
            net.points[*i as usize] = *to;
        }
        let skin = Arc::new(Skin::of(d, &over, &room(&net)));
        let size = Size::of(&net, &bar);
        for (i, _) in &p.moves {
            net.points[*i as usize] = on_skin(&skin, &net.points[*i as usize], net.mirror, size.touch()).map_err(refuse)?;
        }
        let (points, lines) = (net.points.len(), net.lines.clone());
        weld_points(&mut net, size.touch());
        let mut numbered = drop_unused(&mut net);
        meet_lines(&mut net, &*skin, size);
        numbered |= net.points.len() != points || net.lines != lines;
        let old_lines = net.lines.len();
        let notes = if numbered { vec![format!("Its points and lines have other numbers now: {} and {}.", plural(net.points.len() as f64, "point", "points"), plural(old_lines as f64, "line", "lines"))] } else { vec![] };
        put(EDIT, before, &entry, Draft { net, onto: Some(id), old_lines, bar, skin, notes })
    }
}

/// How lines would run over the hull, by the edit's own steps, and what it would refuse them for. Those it can lay are shown all the same.
/// It is asked at each frame of the pointer, so of the network they join only the lines near them are looked at (`reached`): that another
/// line of it can't be laid any more, as the hull changed under it, is said by the edit alone.
pub fn preview_panel_lines(d: &Arc<Design>, c: &Arc<Companion>, lines: &LineInput, o: &LineLook) -> Result<LinesPreview, SohError> {
    let entry = surface_of(d, c)?;
    let before = Before::of(d, c)?;
    let w = match draft(d, c, &entry, lines, o, None, Some(&before)) {
        Ok(w) => w,
        Err(e) => return Ok(LinesPreview { runs: vec![], problem: Some(e.message) }),
    };
    let both = both(&w.net);
    let mut t = Trace::new(On { skin: &w.skin, memo: Some(&before.memo) }, w.size(), both.points);
    let mut runs = vec![];
    for l in both.legs.iter().filter(|l| l.line as usize >= w.old_lines) {
        let mut line: Vec<Vec3> = vec![];
        for r in t.leg(l.a, l.b).unwrap_or_default() {
            let more = t.runs[r].line();
            line.extend_from_slice(&more[usize::from(!line.is_empty()).min(more.len())..]);
        }
        runs.extend((line.len() > 1).then_some(line));
    }
    let problem = lay(&mut t, &both.legs).err().map(|why| refusal(ADD, &why).message);
    Ok(LinesPreview { runs, problem })
}

// ------------------------------------------------------------------ what a caller gives

#[derive(Default)]
struct LineOpts {
    look: LineLook,
    join: Option<PartId>,
}

fn given<'a>(m: &'a Map, k: &str) -> Option<&'a Value> {
    m.get(k).filter(|v| !matches!(v, Value::Undef | Value::Null))
}

/// An object with the look's keys and `more`, and nothing else.
fn with_look<'a>(v: &'a Value, more: &[&str], form: &str, what: &str) -> Result<(&'a Map, LineLook), SohError> {
    let keys: Vec<&str> = LINE_LOOK_KEYS.iter().chain(more).copied().collect();
    let m = only(v, &keys, form).map_err(|w| refusal(what, &w))?;
    Ok((m, read_line_look(m).map_err(|w| refusal(what, &w))?))
}

fn number(v: &Value) -> Option<u32> {
    is_int(Some(v), 0.0, f64::from(u32::MAX)).map(|x| x as u32)
}

impl FromValue for LineOpts {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let (m, look) = with_look(v, &["join"], "the options are { inkFt?, opacity?, color?, mirror?, join? }", ADD)?;
        let id = |v: &Value| is_int(Some(v), 0.0, f64::from(u16::MAX)).map(|x| PartId(x as u16)).ok_or_else(|| refusal(ADD, "join is the part of a network of panel lines"));
        Ok(LineOpts { look, join: given(m, "join").map(id).transpose()? })
    }
}

impl FromValue for LinesPatch {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        const FORM: &str = "the patch is { inkFt?, opacity?, color?, move?, remove?, rebuild? }";
        let refuse = |why: &str| refusal(EDIT, why);
        let (m, look) = with_look(v, &["move", "remove", "rebuild"], FORM, EDIT)?;
        if look.mirror.is_some() {
            return Err(refuse("a network's mirror plane is set when it is made"));
        }
        let to = |v: &Value| {
            let m = only(v, &["point", "to"], "").ok()?;
            let Some(Value::List(l)) = m.get("to") else { return None };
            let [Value::Num(x), Value::Num(y), Value::Num(z)] = l[..] else { return None };
            Some((number(m.get("point")?)?, [x, y, z])).filter(|p| p.1.iter().all(|x| x.is_finite()))
        };
        let all = |k: &str| match given(m, k) {
            None => Some(&[][..]),
            Some(Value::List(l)) => Some(&l[..]),
            _ => None,
        };
        let moves = all("move").and_then(|l| l.iter().map(to).collect::<Option<Vec<_>>>()).ok_or_else(|| refuse("move is a list of { point, to }: a point's number, and where on the hull it goes, [x, y, z] in feet"))?;
        let remove = all("remove").and_then(|l| l.iter().map(number).collect::<Option<Vec<_>>>()).ok_or_else(|| refuse("remove is a list of line numbers, from 0"))?;
        let rebuild = match given(m, "rebuild") {
            None => false,
            Some(Value::Bool(b)) => *b,
            _ => return Err(refuse("rebuild is true or false")),
        };
        Ok(LinesPatch { look, moves, remove, rebuild })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::parts::PartBody;
    use crate::model::testing::{design, plain};

    /// A mesh of quads given counterclockwise from outside.
    fn hull(quads: &[[Vec3; 4]]) -> Arc<Mesh> {
        let mut b = MeshBuilder::new(2 * quads.len(), quads.len());
        for [p, q, r, s] in quads {
            let n = unit(&cross(&sub(q, p), &sub(r, p))).unwrap();
            [p, s, r, r, q, p].into_iter().for_each(|x| b.corner(*x, n, [0.0; 2], &[0]));
            b.face(2, &[0], &[], None);
        }
        b.finish(None)
    }

    /// A surface z(x, y) over -2..2, in columns between `xs` and rows between `ys`.
    fn over(xs: &[f64], ys: &[f64], z: &dyn Fn(f64, f64) -> f64) -> Arc<Mesh> {
        let at = |x: f64, y: f64| [x, y, z(x, y)];
        let quads: Vec<[Vec3; 4]> = xs.windows(2).flat_map(|x| ys.windows(2).map(move |y| (x[0], x[1], y[0], y[1]))).map(|(a, b, c, d)| [at(a, c), at(b, c), at(b, d), at(a, d)]).collect();
        hull(&quads)
    }

    /// Bent by `deg` along x = 0.
    fn bent(deg: f64) -> Arc<Mesh> {
        let slope = (deg / 2.0).to_radians().tan();
        over(&[-2.0, 0.0, 2.0], &[-2.0, 2.0], &move |x, _| -x.abs() * slope)
    }

    fn all_of(m: &Arc<Mesh>) -> Skin {
        Skin::from(std::iter::once(m), &Bounds { min: [-1e3; 3], max: [1e3; 3] })
    }

    fn network(points: Vec<Vec3>, lines: Vec<Vec<u32>>) -> LineNetwork {
        LineNetwork { points, lines, ink_ft: 0.04, opacity: 0.25, color: [0; 3], bar: "".into(), mirror: None, faces: 0 }
    }

    fn laid<'s>(skin: &'s Skin, net: &mut LineNetwork) -> (Trace<'s>, Result<Laid, String>) {
        let size = Size::of(net, &Bar::new());
        meet_lines(net, skin, size);
        let both = both(net);
        let mut t = Trace::new(skin, size, both.points);
        let l = lay(&mut t, &both.legs);
        (t, l)
    }

    /// Legs from a point of the surface in these directions, in degrees, each so long seen from above.
    fn star(m: &Skin, at: [f64; 2], legs: &[(f64, f64)]) -> LineNetwork {
        let down = |x: f64, y: f64| {
            let hit = m.tris.iter().find_map(|t| {
                let z = t.p[0][2] - (t.n[0] * (x - t.p[0][0]) + t.n[1] * (y - t.p[0][1])) / t.n[2];
                (distance(&closest_on_tri(&[x, y, z], &t.p), &[x, y, z]) < 1e-9).then_some(z)
            });
            [x, y, hit.unwrap()]
        };
        let mut points = vec![down(at[0], at[1])];
        points.extend(legs.iter().map(|(deg, l)| down(at[0] + l * deg.to_radians().cos(), at[1] + l * deg.to_radians().sin())));
        network(points, (1..=legs.len() as u32).map(|i| vec![0, i]).collect())
    }

    /// Ink counted at the points of a fine grid over the joint at `c`: nowhere twice, and everywhere a run's own ink is, once. Within a
    /// hundredth of the ink's width of an edge nothing is asked, and `loose` more of it where the hull twists under a run; so little of it may be bare there.
    fn count_ink(what: &str, t: &Trace<'_>, laid: &Laid, c: &Vec3, loose: f64) {
        let ink = t.size.ink;
        let step = ink / 9.7;
        let (mut asked, mut missing) = (0, 0);
        for i in -40..=40 {
            for j in -40..=40 {
                let q = [c[0] + f64::from(i) * step, c[1] + f64::from(j) * step];
                for (k, tri) in t.skin.tris.iter().enumerate() {
                    let z = tri.p[0][2] - (tri.n[0] * (q[0] - tri.p[0][0]) + tri.n[1] * (q[1] - tri.p[0][1])) / tri.n[2];
                    let p = [q[0], q[1], z];
                    // Inside the face, clear of its sides, so that a spot is of one face alone.
                    if !(0..3).all(|e| dot(&cross(&tri.n, &unit(&sub(&tri.p[(e + 1) % 3], &tri.p[e])).unwrap()), &sub(&p, &tri.p[e])) > 1e-6) {
                        continue;
                    }
                    let aside = |s: &Strip| dot(&sub(&p, &t.runs[s.run].o), &t.runs[s.run].m).abs();
                    let inside = |s: &Strip, by: f64| {
                        s.pieces.iter().filter(|x| x.tri == k as u32).any(|x| {
                            (0..x.poly.len()).all(|e| {
                                let (a, b) = (x.poly[e].0, x.poly[(e + 1) % x.poly.len()].0);
                                unit(&sub(&b, &a)).is_none_or(|w| dot(&cross(&tri.n, &w), &sub(&p, &a)) > by)
                            })
                        })
                    };
                    let edge = 0.01 * ink;
                    let twice = laid.strips.iter().filter(|s| aside(s) < ink / 2.0 - edge && inside(s, edge)).count();
                    assert!(twice < 2, "{what}: ink {twice} times at {p:?}");
                    let wanted = laid.strips.iter().any(|s| {
                        let r = &t.runs[s.run];
                        let s_at = r.along(&p, r.starts(), r.stops());
                        aside(s) < ink * (0.49 - loose) && s_at > 1e-6 && s_at < r.len - 1e-6 && distance(&r.at(s_at), &p) < ink
                    });
                    if wanted {
                        asked += 1;
                        let once = laid.strips.iter().filter(|s| aside(s) < ink / 2.0 + edge && inside(s, -edge)).count();
                        missing += usize::from(once == 0);
                    }
                }
            }
        }
        assert!(asked > 100, "{what}: the grid missed the joint");
        // Where a line runs lengthwise over a bend beside another a few degrees off, specks of a hundredth of a foot stay bare: 1 in 950 at 30 degrees, 35 in 746 at 80.
        assert!(missing as f64 <= loose / 3.0 * f64::from(asked), "{what}: no ink at {missing} of {asked}");
    }

    #[test]
    fn ink_lies_once_everywhere_over_a_joint_on_flat_and_bent_hulls() {
        let grid: Vec<f64> = (0..=16).map(|i| -2.0 + f64::from(i) * 0.25).collect();
        let hulls = [
            ("flat", over(&[-2.0, 2.0], &[-2.0, 2.0], &|_, _| 0.0), 0.0),
            ("10", bent(10.0), 0.02),
            ("30", bent(30.0), 0.05),
            ("80", bent(80.0), 0.15),
            ("keel", bent(-60.0), 0.1),
            ("dome", over(&grid, &grid, &|x, y| -0.1 * (x * x + y * y)), 0.05),
        ];
        let joints: [(&str, &[(f64, f64)]); 7] = [
            ("L", &[(20.0, 1.0), (110.0, 1.0)]),
            ("T", &[(20.0, 1.0), (200.0, 1.0), (110.0, 1.0)]),
            ("X", &[(20.0, 1.0), (65.0, 1.0), (200.0, 1.0), (245.0, 1.0)]),
            ("five", &[(10.0, 1.0), (75.0, 1.0), (150.0, 1.0), (220.0, 1.0), (300.0, 1.0)]),
            ("sharp", &[(20.0, 1.2), (28.0, 1.2)]),
            ("sharp three", &[(20.0, 1.2), (32.0, 1.2), (200.0, 1.0)]),
            ("short legs", &[(20.0, 0.1), (140.0, 0.1), (260.0, 1.0)]),
        ];
        for (hull, mesh, loose) in &hulls {
            let skin = all_of(mesh);
            // On the bend, just beside it, and off it.
            for at in [[0.0, 0.0], [0.03, 0.1], [0.3, 0.2]] {
                for (joint, legs) in &joints {
                    let mut net = star(&skin, at, legs);
                    let c = net.points[0];
                    let (t, l) = laid(&skin, &mut net);
                    let l = l.unwrap_or_else(|why| panic!("{joint} on {hull}: {why}"));
                    count_ink(&format!("{joint} on {hull} at {at:?}"), &t, &l, &c, *loose);
                }
            }
        }
    }

    #[test]
    fn every_corner_is_lifted_alike_and_every_normal_is_its_faces() {
        let skin = all_of(&bent(80.0));
        let mut net = star(&skin, [0.0, 0.0], &[(20.0, 1.0), (110.0, 1.0), (230.0, 1.0)]);
        let (t, l) = laid(&skin, &mut net);
        let m = faces_of(&t, &l.unwrap(), &Bar::new(), &[0]);
        let gap = |p: &Vec3| skin.tris.iter().fold(f64::INFINITY, |d, x| d.min(distance(p, &closest_on_tri(p, &x.p))));
        for f in 0..m.faces() {
            for (p, n) in m.shape.pos.view().tris_of(m.tris(f)).zip(m.nrm.view().tris_of(m.tris(f))) {
                // Clockwise from outside.
                let own = unit(&cross(&sub(p[2], p[0]), &sub(p[1], p[0]))).unwrap();
                assert!(n.iter().all(|n| distance(n, &own) < 1e-6));
                assert!(p.iter().all(|p| gap(p) > DECAL_OFFSET_FT - 1e-6 && gap(p) < MOST_LIFT * DECAL_OFFSET_FT + 1e-6));
            }
        }
        // Where strips meet they have the same corners: no two that are near and not the same.
        let all: Vec<&Vec3> = m.shape.pos.view().iter().collect();
        assert!(all.iter().all(|a| all.iter().all(|b| a == b || distance(a, b) > 1e-4)));
    }

    #[test]
    fn a_line_round_the_ship_isnt_cut_again_where_it_comes_by_its_point() {
        // A thin fin: six faces round, 0.06 ft through.
        let ring = |a: Vec2, b: Vec2| [[a[0], -1.0, a[1]], [a[0], 1.0, a[1]], [b[0], 1.0, b[1]], [b[0], -1.0, b[1]]];
        let round = [[1.0, 0.0], [0.8, 0.03], [-0.8, 0.03], [-1.0, 0.0], [-0.8, -0.03], [0.8, -0.03]];
        let quads: Vec<[Vec3; 4]> = (0..6).map(|i| ring(round[i], round[(i + 1) % 6])).map(|q| [q[0], q[1], q[2], q[3]]).collect();
        let mesh = hull(&quads);
        let skin = all_of(&mesh);
        assert!(skin.tris.iter().all(|t| dot(&t.n, &t.p[0]) > 0.0), "the fin faces out");
        let mut net = network(vec![[0.0, 0.0, 0.03], [-0.9, 0.0, 0.015], [-0.9, 0.0, -0.015], [0.0, 0.0, -0.03]], vec![vec![0, 1], vec![2, 3]]);
        let (t, l) = laid(&skin, &mut net);
        let sum: f64 = l.unwrap().strips.iter().flat_map(|s| &s.pieces).map(|x| area(&x.poly)).sum();
        let long: f64 = t.runs.iter().map(|r| r.len).sum();
        assert!((sum - long * 2.0 * 0.04).abs() < 1e-6);
    }

    #[test]
    fn lines_that_touch_or_cross_get_a_point_and_lines_too_near_are_refused_by_number() {
        let skin = all_of(&bent(30.0));
        let mut net = network(vec![[1.0, -1.0, 0.0], [1.0, 1.0, 0.0], [0.5, 0.0, 0.0], [1.5, 0.0, 0.0]], vec![vec![0, 1], vec![2, 3]]);
        net.points.iter_mut().for_each(|p| *p = on_skin(&skin, p, None, 0.01).unwrap());
        assert!(laid(&skin, &mut net).1.is_ok());
        assert!(net.points.len() == 5 && net.lines == [vec![0, 4, 1], vec![2, 4, 3]]);
        // Half an ink apart, then one and a half strips.
        for (apart, fine) in [(0.02, false), (0.12, true)] {
            let mut net = network(vec![[0.5, -1.0, 0.0], [0.5, 1.0, 0.0], [0.5 + apart, -1.0, 0.0], [0.5 + apart, 1.0, 0.0]], vec![vec![0, 1], vec![2, 3]]);
            net.points.iter_mut().for_each(|p| *p = on_skin(&skin, p, None, 0.01).unwrap());
            let made = laid(&skin, &mut net).1.map(|_| ());
            assert!(made.is_ok() == fine && made.err().is_none_or(|why| why.starts_with("lines 0 and 1 ")));
        }
        // Off the edge.
        let mut net = network(vec![skin.tris[0].p[0], [1.0, 0.0, -9.0]], vec![vec![0, 1]]);
        assert!(laid(&skin, &mut net).1.is_err_and(|why| why.starts_with("line 0: the hull isn't there")));
    }

    #[test]
    fn a_mirrored_line_that_crosses_the_plane_meets_its_twin_on_it() {
        let skin = all_of(&bent(30.0));
        let mut net = network(vec![[-0.5, -0.5, 0.0], [0.5, 0.5, 0.0]], vec![vec![0, 1]]);
        net.mirror = Some((Axis::X, 0.0));
        net.points.iter_mut().for_each(|p| *p = on_skin(&skin, p, net.mirror, 0.01).unwrap());
        let (t, l) = laid(&skin, &mut net);
        assert!(net.points.len() == 3 && net.points[2][0].abs() < ON_MIRROR_FT);
        count_ink("mirrored", &t, &l.unwrap(), &net.points[2], 0.05);
    }

    #[test]
    fn a_preview_takes_only_the_lines_near_and_shows_what_the_whole_network_gives() {
        let steps = |lo: f64, hi: f64| (0..=((hi - lo) * 2.0) as u32).map(|i| lo + f64::from(i) * 0.5).collect::<Vec<f64>>();
        let z = |x: f64, y: f64| -0.01 * (x * x + y * y);
        let d = design(vec![Arc::new(plain(1, HULL, 0, PartBody::List { mesh: over(&steps(-3.0, 20.0), &steps(-3.0, 3.0), &z), suffix: Arc::default() }))]);
        let at = |x: f64, y: f64| [x, y, z(x, y)];
        let op = AddPanelLines { lines: LineInput::Points(vec![vec![at(0.0, -1.0), at(0.0, 1.0)], vec![at(18.0, -1.0), at(18.0, 1.0)]]), look: LineLook::default(), join: None };
        let s = crate::model::edit::run(&crate::model::edit::Edit::internal(Arc::new(op)), &State::new(d, Arc::default()), &mut Cx::default()).unwrap().state;
        let (d, c, o) = (s.design(), s.companion(), LineLook::default());
        let entry = surface_of(d, c).unwrap();
        // The pointer goes to and fro over the first line, and comes by the same places again.
        for y in [0.1, 0.2, 0.3, 0.2, 0.1, 0.1] {
            let line = LineInput::Points(vec![vec![at(-0.6, 0.0), at(0.7, y)]]);
            let whole = draft(d, c, &entry, &line, &o, None, None).unwrap();
            let kept = Before::of(d, c).unwrap();
            let near = draft(d, c, &entry, &line, &o, None, Some(&kept)).unwrap();
            assert!(whole.old_lines == 2 && near.old_lines == 1 && near.onto == whole.onto && near.onto.is_some());
            let both = both(&whole.net);
            let mut t = Trace::new(&*whole.skin, whole.size(), both.points);
            let mut want: Vec<Vec3> = vec![];
            for l in both.legs.iter().filter(|l| l.line as usize >= whole.old_lines) {
                t.leg(l.a, l.b).unwrap().iter().for_each(|r| want.extend(t.runs[*r].line()));
            }
            want.dedup();
            let got = preview_panel_lines(d, c, &line, &o).unwrap();
            let mut runs: Vec<Vec3> = got.runs.concat();
            runs.dedup();
            assert!(got.problem.is_none() && runs.len() == want.len() && runs.iter().zip(&want).all(|(a, b)| distance(a, b) < 1e-9), "{y}: {runs:?} {want:?}");
        }
    }

    #[test]
    fn a_bar_reads_back_and_edges_chain_where_they_bend_little() {
        let own = Bar::read(&Image::from_png(&Bar::draw(Bar::rows_for(0.2)).unwrap()).unwrap()).unwrap();
        assert!(own.rows == Some(Bar::rows_for(0.2)) && own.across_v && own.middle == 0.5 && own.ink == 0.5 && own.half_inks() == 1.0);
        assert!(own.uv(0.0, 0.5) == [0.0, 0.75]);
        let (a, b, c, d) = ([0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.1, 0.0], [2.0, 1.0, 0.0]);
        let (points, lines) = runs_of(&LineInput::Edges(vec![[b, c], [a, b], [d, c]])).unwrap();
        assert!(points.len() == 4 && lines.len() == 2 && lines.iter().map(Vec::len).sum::<usize>() == 5);
    }

    #[test]
    fn a_moved_point_gives_what_a_fresh_network_does_and_strips_cut_by_hand_are_refused() {
        let d = design(vec![Arc::new(plain(1, HULL, 0, PartBody::List { mesh: bent(30.0), suffix: Arc::default() }))]);
        let s = State::new(d, Arc::default());
        let lines = |y: f64| AddPanelLines { lines: LineInput::Points(vec![vec![[-1.0, 0.0, -0.268], [1.0, y, -0.268]]]), look: LineLook::default(), join: None };
        let run = |op: Arc<dyn Op>, s: &State| crate::model::edit::run(&crate::model::edit::Edit::internal(op), s, &mut Cx::default()).map(|x| x.state);
        let edit = |patch: LinesPatch| Arc::new(EditPanelLines { part: PartId(2), patch });
        let one = run(Arc::new(lines(0.0)), &s).unwrap();
        let moved = run(edit(LinesPatch { moves: vec![(1, [1.0, 0.7, -0.268])], ..LinesPatch::default() }), &one).unwrap();
        let fresh = run(Arc::new(lines(0.7)), &s).unwrap();
        let mesh = |s: &State| part_faces(s.design().parts.held(PartId(2)).unwrap()).unwrap().clone();
        assert!(mesh(&moved).shape.pos.same_bits(&mesh(&fresh).shape.pos) && mesh(&moved).nrm.same_bits(&mesh(&fresh).nrm));
        // A face taken out by hand.
        let m = mesh(&one);
        let mut b = MeshBuilder::new(2, 1);
        b.copy_face(&m, 0);
        let (cut, _) = replace_geometry(one.design(), PartId(2), &b.finish(None), &ReplaceGeometryOpts::default()).unwrap();
        let cut = State::new(cut, one.companion().clone());
        let wide = LineLook { ink_ft: Some(0.05), ..LineLook::default() };
        assert!(run(edit(LinesPatch { look: wide.clone(), ..LinesPatch::default() }), &cut).is_err_and(|e| e.message.contains("rebuild: true")));
        assert!(run(edit(LinesPatch { look: wide, rebuild: true, ..LinesPatch::default() }), &cut).is_ok());
    }
}
