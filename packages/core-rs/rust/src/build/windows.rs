// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Windows (build/windows.ts): an opening cut through a hull and a room's wall, and the Mesh walls between them that are
//! named; the hole lined; and glass at the skin, as the designer's Window Jig makes them (AuScParts::JigCutParts,
//! OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:2010-2128). Unlike the jig, each face is cut by the outline
//! alone and not along the jig's whole planes, the hole runs square to the skin unless told otherwise, and what would
//! come out blind, cracked or in another part's way is refused.

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::geometry::rasterise::part_faces as mesh_of;
use crate::build::cdt::{refine, triangulate, Fatten};
use crate::build::hull::faces::faces_of;
use crate::build::hull::kernel::{corner_of, Corner};
use crate::build::hull::welded_view::welded_view;
use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
use crate::build::rooms::InTurnResult;
use crate::checks::diagnostics_shape::{is_sliver, SLIVER_ALTITUDE_FT};
use crate::format::binary::QColor;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::{decode_face_attr, encode_face_attr, FaceAttr};
use crate::format::part_types::*;
use crate::format::parts::{part_family, part_type_name, Family, Part, PartBody, PartId, PartKind};
use crate::geometry::obstruction::{live, live_of};
use crate::geometry::rasterise::{each_tri, mesh_tris, tri_normal};
use crate::geometry::rays::face_list_extents;
use crate::given::TypeOrName;
use crate::js::jsmath::{acos, cos, hypot2, sin, tan};
use crate::js::jsnum::{fround, js_max, js_min, js_round, js_sign, to_fixed, to_js_string, to_precision};
use crate::js::json::Map;
use crate::js::map::{JsMap, JsSet};
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::args::FromValue;
use crate::model::commands::{add_part, motions_with_reseats, replace_geometry, ReplaceGeometryOpts};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::names::{check_names, like_name};
use crate::model::state_parts::decode_state_meshes;
use crate::planned::Makers;
use crate::vec3::{add, area_twice, box_of, cross, dot, length, lerp, scale, sub, unit_recip, Vec2, Vec3};
use crate::wire::Value;
use std::cmp::Ordering;
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::f64::consts::PI;
use std::rc::Rc;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("addWindow", |a, _| Ok(Arc::new(AddWindow { where_: a.typed(0, WINDOW_WHAT)?, at: a.typed(1, WINDOW_WHAT), opts: a.typed_or_default(2, WINDOW_WHAT) })));
    makers.add("addWindscreen", |a, _| Ok(Arc::new(AddWindscreen { where_: a.typed(0, WINDSCREEN)?, at: a.typed(1, WINDSCREEN), opts: a.typed_or_default(2, WINDSCREEN) })));
}

/// Which parts a window goes through.
#[derive(Clone)]
pub struct WindowIn {
    /// The Room part whose wall it opens.
    pub room: Option<PartId>,
    /// The Hull part whose skin it opens, or several that meet edge to edge under the opening.
    pub hull: Vec<PartId>,
    /// Mesh walls or linings between the two (or behind the hull, when there is no Room), cut too.
    pub through: Option<Vec<f64>>,
}

#[derive(Clone)]
pub struct WindowAt {
    /// The opening's middle: a point on the room's wall or the hull's skin, or within 4 ft of it.
    pub center: Vec3,
    /// A rectangle's width and height, in feet, and the radius its corners are rounded to (default 0).
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub radius: Option<f64>,
    /// Or any outline: [across, up] corners in feet from the middle, across running to the right as seen from outside.
    pub polygon: Option<Vec<Vec2>>,
    /// Which way the opening runs out: 'skin' (the default), square to the skin, on average over the opening; 'straight', straight out of the room's wall; or a vector pointing out of the ship.
    pub direction: Option<WindowAtDirection>,
    /// Which way is up on it (default: up, or the bow on a window that looks straight up or down).
    pub up: Option<Vec3>,
}

#[derive(Clone)]
pub enum WindowAtDirection {
    Point(Vec3),
    Skin,
    Straight,
}

/// A face's looks, over what it would otherwise have: the texture slot, a paint color (0 to 1 each) or theme color.
#[derive(Clone, Default)]
pub struct WindowPaint {
    pub slot: Option<u8>,
    pub color: Option<Vec3>,
    pub color_theme: Option<f64>,
    pub self_illumination: Option<f64>,
    pub shine: Option<f64>,
    pub reflectivity: Option<f64>,
}

#[derive(Clone, Default)]
pub struct AddWindowOptions {
    /// The glass.
    pub glass: Option<AddWindowOptionsGlass>,
    /// The lining between the walls.
    pub jamb: Option<AddWindowOptionsJamb>,
    /// A raised rim round the opening: how wide, how far it stands off the wall (default 0.15 ft), and where (default outside).
    pub frame: Option<AddWindowOptionsFrame>,
    /// Bars across the glass: how many up and down and how many across, how wide (default 0.2 ft) and how deep (default 0.3 ft).
    pub mullions: Option<AddWindowOptionsMullions>,
    /// A row of `count` windows, `spacing` feet apart from middle to middle, across (or 'up'), the row's middle at `center`.
    pub row: Option<AddWindowOptionsRow>,
    /// How the glass is parted: 'each' window its own Window part (the default), 'all' one part, or each 'pane' between mullions its own.
    pub panes: Option<AddWindowOptionsPanes>,
    /// What to do about a window that sees nothing, or can't be seen into, for a part before or behind it: 'refuse' (the default) or 'allow'.
    pub blind: Option<AddWindowOptionsBlind>,
    /// The glass's group (default: the room's, whose light it then glows with; without a room, the first wall's or the hull's).
    pub group: Option<String>,
}

#[derive(Clone, Default)]
pub struct AddWindowOptionsGlass {
    pub slot: Option<u8>,
    pub color: Option<Vec3>,
    pub color_theme: Option<f64>,
    pub self_illumination: Option<f64>,
    pub shine: Option<f64>,
    pub reflectivity: Option<f64>,
    /// 0 (clear) to 1 (opaque).
    pub opacity: Option<f64>,
    /// How far in from the skin the glass stands, in feet (default 0, flush, as the jig makes it).
    pub inset: Option<f64>,
    /// Keep the plating's texture and paint on it, as the jig does (default false).
    pub plating: Option<bool>,
    /// Shade it as one curved pane, as the jig does (default true); false keeps the skin's own shading.
    pub smooth: Option<bool>,
}

#[derive(Clone, Default)]
pub struct AddWindowOptionsJamb {
    pub slot: Option<u8>,
    pub color: Option<Vec3>,
    pub color_theme: Option<f64>,
    pub self_illumination: Option<f64>,
    pub shine: Option<f64>,
    pub reflectivity: Option<f64>,
    pub splay: Option<f64>,
    pub eye: Option<Vec3>,
}

#[derive(Clone)]
pub struct AddWindowOptionsFrame {
    pub slot: Option<u8>,
    pub color: Option<Vec3>,
    pub color_theme: Option<f64>,
    pub self_illumination: Option<f64>,
    pub shine: Option<f64>,
    pub reflectivity: Option<f64>,
    pub width: f64,
    pub depth: Option<f64>,
    pub side: Option<AddWindowOptionsFrameSide>,
}

named! {
    pub enum AddWindowOptionsFrameSide {
        Outside = "outside",
        Inside = "inside",
        Both = "both",
    }
}

#[derive(Clone, Default)]
pub struct AddWindowOptionsMullions {
    pub slot: Option<u8>,
    pub color: Option<Vec3>,
    pub color_theme: Option<f64>,
    pub self_illumination: Option<f64>,
    pub shine: Option<f64>,
    pub reflectivity: Option<f64>,
    pub vertical: Option<f64>,
    pub horizontal: Option<f64>,
    pub width: Option<f64>,
    pub depth: Option<f64>,
}

#[derive(Clone)]
pub struct AddWindowOptionsRow {
    pub count: f64,
    pub spacing: f64,
    pub along: Option<AddWindowOptionsRowAlong>,
}

named! {
    pub enum AddWindowOptionsRowAlong {
        Across = "across",
        Up = "up",
    }
}

named! {
    pub enum AddWindowOptionsPanes {
        Each = "each",
        All = "all",
        Pane = "pane",
    }
}

named! {
    pub enum AddWindowOptionsBlind {
        Refuse = "refuse",
        Allow = "allow",
    }
}

#[derive(Clone)]
pub struct WindscreenAt {
    /// The pilot's eye: a point in the room.
    pub eye: Vec3,
    /// Which way it looks (default forward, [0, 1, 0]), and which way is up to it (default [0, 0, 1]).
    pub aim: Option<Vec3>,
    pub up: Option<Vec3>,
    /// How far it is to see, in degrees off the aim, 1 to 75 each way.
    pub left: f64,
    pub right: f64,
    pub upward: f64,
    pub downward: f64,
    /// Rounds its corners, in feet where the aim meets the skin (default 0).
    pub radius: Option<f64>,
}

/// Adds a window, or a row of them, as one undoable step: cuts the opening out of the room's wall, the hull's skin and the Mesh walls between them that are named; lines the hole between wall and skin; and glazes it at the skin.
#[derive(Clone)]
pub struct AddWindow {
    pub where_: WindowIn,
    /// Its place and options, or why they are none: a part that isn't there is refused before them.
    pub at: Result<WindowAt, SohError>,
    pub opts: Result<AddWindowOptions, SohError>,
}

impl Op for AddWindow {
    fn label(&self) -> String {
        if self.count() > 1.0 { format!("Add {} windows", to_js_string(self.count())) } else { "Add window".into() }
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let d = before.design();
        walls_of(d, &self.where_, WINDOW_WHAT)?;
        let (at, opts) = (self.at.as_ref().map_err(Clone::clone)?, self.opts.as_ref().map_err(Clone::clone)?);
        let r = make_window(d, &self.where_, at, opts, WINDOW_WHAT)?;
        let motions = motions_with_reseats(d, &r.design, vec![]);
        Ok(Made::new(r.design, r.change).moving(motions))
    }
}

/// Adds a windscreen: the opening in the skin that an eye at a seat needs to see `left`, `right`, `upward` and `downward` degrees off where it looks, over as many facets (and Hull parts that meet edge to edge) as that takes, its ...
#[derive(Clone)]
pub struct AddWindscreen {
    pub where_: WindowIn,
    /// As a window's.
    pub at: Result<WindscreenAt, SohError>,
    pub opts: Result<AddWindowOptions, SohError>,
}

impl Op for AddWindscreen {
    fn label(&self) -> String {
        "Add windscreen".into()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let d = before.design();
        let r = make_windscreen(d, &self.where_, &self.at, &self.opts)?;
        let motions = motions_with_reseats(d, &r.design, vec![]);
        Ok(Made::new(r.design, r.change).moving(motions))
    }
}

// ------------------------------------------------------------------ the numbers

/// The jig's glass between a hull and a room (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:2080), and where there is only one pane (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:2140).
pub const WINDOW_OPACITY: f64 = 0.25;
const SINGLE_PANE_OPACITY: f64 = 1.0;
/// A face counts as facing along the window when its normal's share of the window's direction is over this (78° off).
const FACING: f64 = 0.2;
/// Points of an outline this near are one, and a rounded corner smaller than four times this is square: 0.005 ft (1.5 mm).
const SNAP_FT: f64 = 0.005;
/// An outline passing this near a corner or edge of the faces it cuts goes through it, measured in (u, v): the height the sliver-faces note calls thin.
const CUT_SNAP_FT: f64 = SLIVER_ALTITUDE_FT;
/// A point added inside a cut face stays this far from the face's edges, the cut's lines and every corner.
const FAT_CLEAR_FT: f64 = 2.0 * SLIVER_ALTITUDE_FT;
/// The narrowest strip of wall left between an opening and the wall's end, or the next opening.
const STRIP_FT: f64 = 0.02;
/// The thinnest wall a jamb is made in.
const MIN_JAMB_FT: f64 = 0.02;
/// How far in front of and behind the walls a part is in the window's way.
const CLEAR_FT: f64 = 0.1;
/// How far from the point given the wall may be.
const REACH_FT: f64 = 4.0;
/// Corners nearer than this are one corner. Over the game's own 1e-5: the samples have corners that should be one up to 1e-4 ft apart.
const WELD_FT: f64 = 2e-4;
/// How deep the straight lip of a splayed jamb is, at the skin.
const LIP_FT: f64 = 0.1;
const MAX_SPLAY: f64 = 70.0;
/// How far inside the wall a part may stand and still hide the window from the room.
const BLIND_IN_FT: f64 = 1.0;
/// The share of the lines out of a window that must see past what is before it.
const SEEN_SHARE: f64 = 0.1;
/// A face at least this opaque can't be seen through.
const SOLID_OPACITY: f64 = 0.8;
/// Plain glass.
pub const GLASS_COLOR: Vec3 = [0.45, 0.55, 0.62];
const MAX_WINDOWS: f64 = 100.0;
const MAX_OUTLINE: usize = 200;
const MAX_MULLIONS: f64 = 20.0;
/// Nothing nearer the eye than this is seen.
const NEAR_EYE: f64 = 0.1;
const COVER_TOL: f64 = 1e-5;
/// The sizes a window is tried at: a cut that comes out unclean is most often clean a hair larger or smaller.
const TRIES: [f64; 4] = [1.0, 0.997, 1.003, 0.99];

/// How much less than its outline an opening may measure once its lines have gone through corners near them.
pub fn opening_slack(perimeter: f64) -> f64 {
    CUT_SNAP_FT * perimeter + PI * (CUT_SNAP_FT * CUT_SNAP_FT)
}

fn f2(x: f64) -> String {
    if x.abs() < 0.005 { "0.00".to_owned() } else { to_fixed(x, 2) }
}

fn at3(p: &Vec3) -> String {
    format!("({}, {}, {})", f2(p[0]), f2(p[1]), f2(p[2]))
}

fn no<T>(what: &str, text: impl std::fmt::Display) -> Result<T, SohError> {
    Err(SohError::new(format!("{what}: {text}")))
}

/// Why a window can't be made: a cut that came out unclean, which another size may mend, or anything else.
enum Halt {
    BadCut(SohError),
    Refused(SohError),
}

impl From<SohError> for Halt {
    fn from(e: SohError) -> Halt {
        Halt::Refused(e)
    }
}

impl Halt {
    fn split(self) -> (bool, SohError) {
        match self {
            Halt::BadCut(e) => (true, e),
            Halt::Refused(e) => (false, e),
        }
    }
}

// ------------------------------------------------------------------ the window's own plane

/// Where a window is: (u, v) across it and up it, `n` out of the ship. With an eye, (u, v) is where a line of sight crosses the plane `far` from it.
#[derive(Clone)]
struct Frame {
    o: Vec3,
    u: Vec3,
    v: Vec3,
    n: Vec3,
    eye: Option<Vec3>,
    far: f64,
    /// The way what stands off the skin goes.
    m: Vec3,
}

impl Frame {
    fn from(&self) -> Vec3 {
        self.eye.unwrap_or(self.o)
    }

    /// How far out a point is.
    fn s(&self, p: &Vec3) -> f64 {
        dot(&sub(p, &self.from()), &self.n)
    }

    fn uv(&self, p: &Vec3) -> Vec2 {
        let d = sub(p, &self.from());
        let k = if self.eye.is_some() { self.far / dot(&d, &self.n) } else { 1.0 };
        [dot(&d, &self.u) * k, dot(&d, &self.v) * k]
    }

    fn point(&self, q: &Vec2, s: f64) -> Vec3 {
        let k = if self.eye.is_some() { s / self.far } else { 1.0 };
        add(&self.from(), &add(&scale(&self.u, q[0] * k), &add(&scale(&self.v, q[1] * k), &scale(&self.n, s))))
    }

    fn plane(&self) -> f64 {
        if self.eye.is_some() { self.far } else { 0.0 }
    }

    /// Which way the opening runs at a point of it.
    fn line(&self, q: &Vec2) -> Vec3 {
        match &self.eye {
            None => self.n,
            Some(eye) => unit_recip(&sub(&self.point(q, self.far), eye)),
        }
    }
}

fn lerp2(a: &Vec2, b: &Vec2, k: f64) -> Vec2 {
    [a[0] + k * (b[0] - a[0]), a[1] + k * (b[1] - a[1])]
}

fn turn(o: &Vec2, a: &Vec2, b: &Vec2) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

fn area_of(p: &[Vec2]) -> f64 {
    area_twice(p) / 2.0
}

fn apart2(a: &Vec2, b: &Vec2) -> f64 {
    hypot2(a[0] - b[0], a[1] - b[1])
}

/// The sides of a closed outline.
fn sides(p: &[Vec2]) -> impl Iterator<Item = (&Vec2, &Vec2)> {
    (0..p.len()).map(|i| (&p[i], &p[(i + 1) % p.len()]))
}

fn inside(poly: &[Vec2], q: &Vec2) -> bool {
    let mut r = false;
    for (i, a) in poly.iter().enumerate() {
        let b = &poly[(i + poly.len() - 1) % poly.len()];
        if (a[1] > q[1]) != (b[1] > q[1]) && q[0] < ((b[0] - a[0]) * (q[1] - a[1])) / (b[1] - a[1]) + a[0] {
            r = !r;
        }
    }
    r
}

/// Where the lines through ab and cd cross, as a share of each.
fn crossing(a: &Vec2, b: &Vec2, c: &Vec2, d: &Vec2) -> Option<[f64; 2]> {
    let (r, s) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let den = r[0] * s[1] - r[1] * s[0];
    if den.abs() < 1e-14 * (hypot2(r[0], r[1]) * hypot2(s[0], s[1]) + 1e-30) {
        return None;
    }
    let w = [c[0] - a[0], c[1] - a[1]];
    Some([(w[0] * s[1] - w[1] * s[0]) / den, (w[0] * r[1] - w[1] * r[0]) / den])
}

/// How far `q` is from the piece ab, and the share of the way along it that is nearest.
fn seg_dist(a: &Vec2, b: &Vec2, q: &Vec2) -> (f64, f64) {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l2 = d[0] * d[0] + d[1] * d[1];
    let t = if l2 > 0.0 { js_max(0.0, js_min(1.0, ((q[0] - a[0]) * d[0] + (q[1] - a[1]) * d[1]) / l2)) } else { 0.0 };
    (hypot2(a[0] + t * d[0] - q[0], a[1] + t * d[1] - q[1]), t)
}

fn rounded_rect(w: f64, h: f64, r: f64) -> Vec<Vec2> {
    let (x, y) = (w / 2.0, h / 2.0);
    if r <= 0.0 {
        return vec![[-x, -y], [x, -y], [x, y], [-x, y]];
    }
    let mut out: Vec<Vec2> = vec![];
    let steps = js_max(1.0, js_min(8.0, js_round((r * PI) / 2.0 / 0.06)));
    for q in 0..4 {
        let cx = if q == 0 || q == 3 { 1.0 } else { -1.0 } * (x - r);
        let cy = if q < 2 { 1.0 } else { -1.0 } * (y - r);
        for k in 0..=steps as u32 {
            let a = ((f64::from(q) + f64::from(k) / steps) * PI) / 2.0;
            let p = [cx + r * cos(a), cy + r * sin(a)];
            if out.last().is_none_or(|l| apart2(&p, l) > 1e-6) {
                out.push(p);
            }
        }
    }
    if apart2(&out[0], &out[out.len() - 1]) <= 1e-6 {
        out.pop();
    }
    out
}

/// The outline moved out by `w` on every side.
fn grow(poly: &[Vec2], w: f64) -> Vec<Vec2> {
    let n = poly.len();
    (0..n)
        .map(|i| {
            let (a, p, b) = (&poly[(i + n - 1) % n], &poly[i], &poly[(i + 1) % n]);
            let (la, lb) = (apart2(p, a), apart2(b, p));
            let na = [(p[1] - a[1]) / la, -(p[0] - a[0]) / la];
            let nb = [(b[1] - p[1]) / lb, -(b[0] - p[0]) / lb];
            let k = w / js_max(0.2, 1.0 + na[0] * nb[0] + na[1] * nb[1]);
            [p[0] + (na[0] + nb[0]) * k, p[1] + (na[1] + nb[1]) * k]
        })
        .collect()
}

fn self_crosses(p: &[Vec2]) -> bool {
    let n = p.len();
    let on = |x: f64| (-1e-9..=1.0 + 1e-9).contains(&x);
    (0..n).any(|i| (i + 2..n).filter(|j| !(i == 0 && *j == n - 1)).any(|j| crossing(&p[i], &p[(i + 1) % n], &p[j], &p[(j + 1) % n]).is_some_and(|x| on(x[0]) && on(x[1]))))
}

fn overlap(a: &[Vec2], b: &[Vec2]) -> bool {
    let on = |x: f64| (0.0..=1.0).contains(&x);
    a.iter().any(|p| inside(b, p)) || b.iter().any(|p| inside(a, p)) || sides(a).any(|(p, q)| sides(b).any(|(r, s)| crossing(p, q, r, s).is_some_and(|x| on(x[0]) && on(x[1]))))
}

/// The area a triangle and an outline share.
fn shared_area(t: &[Vec2; 3], poly: &[Vec2]) -> f64 {
    let t = if area_of(t) >= 0.0 { *t } else { [t[2], t[1], t[0]] };
    let mut q = poly.to_vec();
    for i in 0..3 {
        let (a, b) = (&t[i], &t[(i + 1) % 3]);
        let mut out = Vec::with_capacity(q.len() + 1);
        for (p, r) in sides(&q) {
            let (sp, sr) = (turn(a, b, p), turn(a, b, r));
            if sp >= 0.0 {
                out.push(*p);
            }
            if (sp >= 0.0) != (sr >= 0.0) {
                out.push(lerp2(p, r, sp / (sp - sr)));
            }
        }
        q = out;
        if q.is_empty() {
            break;
        }
    }
    if q.len() >= 3 { area_of(&q).abs() } else { 0.0 }
}

/// A box in a plane: least and most u, least and most v.
type Box2 = [f64; 4];

fn box2(o: &[Vec2]) -> Box2 {
    let least = |k: usize| o.iter().fold(f64::INFINITY, |m, p| js_min(m, p[k]));
    let most = |k: usize| o.iter().fold(f64::NEG_INFINITY, |m, p| js_max(m, p[k]));
    [least(0), most(0), least(1), most(1)]
}

fn meets(b: &Box2, uv: &[Vec2; 3]) -> bool {
    let t = box2(uv);
    t[1] >= b[0] && t[0] <= b[1] && t[3] >= b[2] && t[2] <= b[3]
}

// ------------------------------------------------------------------ the outlines of what is cut

#[derive(Clone)]
struct Bar {
    axis: usize,
    from: f64,
    to: f64,
}

#[derive(Clone)]
struct Shape {
    opening: Vec<Vec2>,
    rim: Option<Vec<Vec2>>,
    bars: Vec<Bar>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Pane,
    Bar,
    Rim,
}

/// What a piece of a cut wall is: of which window, and which pane of it.
#[derive(Clone, Copy)]
struct Cls {
    w: usize,
    kind: Kind,
    pane: i64,
}

fn classify(shapes: &[Shape], q: &Vec2) -> Option<Cls> {
    for (w, s) in shapes.iter().enumerate() {
        if inside(&s.opening, q) {
            let mut pane = 0;
            for b in &s.bars {
                if q[b.axis] > b.from && q[b.axis] < b.to {
                    return Some(Cls { w, kind: Kind::Bar, pane: -1 });
                }
                if q[b.axis] >= b.to {
                    pane += if b.axis == 0 { 1 } else { MAX_MULLIONS as i64 + 1 };
                }
            }
            return Some(Cls { w, kind: Kind::Pane, pane });
        }
        if s.rim.as_ref().is_some_and(|r| inside(r, q)) {
            return Some(Cls { w, kind: Kind::Rim, pane: -1 });
        }
    }
    None
}

/// The lines of a cut, parted where they cross.
struct Lines {
    pts: Vec<Vec2>,
    segs: Vec<[u32; 2]>,
}

fn arrange(raw: &[[Vec2; 2]]) -> Lines {
    let mut pts: Vec<Vec2> = vec![];
    let mut segs: JsMap<(u32, u32), [u32; 2]> = JsMap::new();
    for [a, b] in raw {
        let mut ts = vec![(0.0, *a), (1.0, *b)];
        for [c, d] in raw {
            if let Some([x, y]) = crossing(a, b, c, d) {
                if x > 0.0 && x < 1.0 && (-1e-9..=1.0 + 1e-9).contains(&y) {
                    ts.push((x, lerp2(a, b, x)));
                }
            }
        }
        sort_by_first(&mut ts);
        let ids: Vec<u32> = ts
            .iter()
            .map(|(_, p)| {
                pts.iter().position(|q| apart2(q, p) < SNAP_FT).unwrap_or_else(|| {
                    pts.push(*p);
                    pts.len() - 1
                }) as u32
            })
            .collect();
        for w in ids.windows(2).filter(|w| w[0] != w[1]) {
            segs.set((w[0].min(w[1]), w[0].max(w[1])), [w[0], w[1]]);
        }
    }
    Lines { pts, segs: segs.values().copied().collect() }
}

fn sort_by_first<T>(l: &mut [(f64, T)]) {
    l.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(Ordering::Equal));
}

/// The lines across an opening at one place on an axis.
fn bar_segs(opening: &[Vec2], axis: usize, at: f64) -> Vec<[Vec2; 2]> {
    let other = 1 - axis;
    let mut xs: Vec<f64> = sides(opening)
        .filter(|(a, b)| (a[axis] > at) != (b[axis] > at))
        .map(|(a, b)| a[other] + ((at - a[axis]) / (b[axis] - a[axis])) * (b[other] - a[other]))
        .collect();
    xs.sort_by(|p, q| p.partial_cmp(q).unwrap_or(Ordering::Equal));
    let pt = |x: f64| if axis == 0 { [at, x] } else { [x, at] };
    xs.as_chunks().0.iter().map(|[a, b]| [pt(*a), pt(*b)]).collect()
}

fn lines_of(list: &[Shape], rims: bool, bars: bool) -> Lines {
    let mut raw = vec![];
    for s in list {
        raw.extend(sides(&s.opening).map(|(a, b)| [*a, *b]));
        if let Some(r) = s.rim.as_ref().filter(|_| rims) {
            raw.extend(sides(r).map(|(a, b)| [*a, *b]));
        }
        for b in s.bars.iter().filter(|_| bars) {
            raw.extend(bar_segs(&s.opening, b.axis, b.from));
            raw.extend(bar_segs(&s.opening, b.axis, b.to));
        }
    }
    arrange(&raw)
}

fn bare_of(list: &[Shape], rims: bool, bars: bool) -> Vec<Shape> {
    list.iter().map(|s| Shape { opening: s.opening.clone(), rim: s.rim.clone().filter(|_| rims), bars: if bars { s.bars.clone() } else { vec![] } }).collect()
}

fn closed(n: usize) -> Vec<[u32; 2]> {
    (0..n as u32).map(|k| [k, (k + 1) % n as u32]).collect()
}

fn convex_pieces(poly: &[Vec2], what: &str) -> Result<Vec<[Vec2; 3]>, SohError> {
    let tris = triangulate(poly, &closed(poly.len()), what)?.tris;
    Ok(tris.iter().map(|t| t.map(|i| poly[i as usize])).filter(|t| inside(poly, &third(t))).collect())
}

fn third(t: &[Vec2; 3]) -> Vec2 {
    [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0]
}

// ------------------------------------------------------------------ the walls as they are cut

/// A triangle, its corners welded to their neighbors', and as the part has them where that moved one.
struct Tri3 {
    v: [Corner; 3],
    filed: Option<Box<[Corner; 3]>>,
}

impl Tri3 {
    fn filed(&self) -> &[Corner; 3] {
        self.filed.as_deref().unwrap_or(&self.v)
    }

    fn pos(&self) -> [Vec3; 3] {
        [self.v[0].pos, self.v[1].pos, self.v[2].pos]
    }
}

/// The face as the user has it (build/hull/FACES.md) that a stored one, or a piece of it, is of.
#[derive(Clone, Copy, PartialEq)]
struct UserFace {
    /// Its number, counted on over the parts of the wall (`user_faces`).
    number: u32,
    /// Several stored faces joined into one: its outline stays, whatever lies beside it.
    joined: bool,
}

/// A face of a wall while it is cut.
#[derive(Clone)]
struct WFace {
    kind: u8,
    attr: Rc<[u8]>,
    tris: Vec<Rc<Tri3>>,
    /// Its place among the wall's own faces, for one that is still whole.
    own: Option<u32>,
    /// None for a new one, and for a piece cut from several that lay side by side.
    of: Option<UserFace>,
}

fn one_tri(attr: Rc<[u8]>, t: Rc<Tri3>, of: Option<UserFace>) -> WFace {
    WFace { kind: 1, attr, tris: vec![t], own: None, of }
}

fn tri_face(v: [Corner; 3], attr: &Rc<[u8]>) -> WFace {
    one_tri(attr.clone(), Rc::new(Tri3 { v, filed: None }), None)
}

/// The user's face each stored face of a part is of; `start`: the place of its first face among its wall's.
fn user_faces(m: &Arc<Mesh>, start: u32) -> Vec<UserFace> {
    let faces = faces_of(welded_view(m));
    let sizes = m.groups.as_ref().map(|g| g.sizes());
    (0..m.faces()).map(|f| UserFace { number: start + faces.of(f).map_or(f, |x| x.number), joined: sizes.as_ref().is_some_and(|s| s[m.group_of(f) as usize] > 1) }).collect()
}

/// A triangle as the window sees it.
struct Seen {
    uv: [Vec2; 3],
    s: [f64; 3],
    facing: f64,
    eye: bool,
    normal: Vec3,
}

fn seen(f: &Frame, v: &[Vec3; 3]) -> Option<Seen> {
    let normal = tri_normal(v);
    if !finite3(&normal) {
        return None;
    }
    let s = v.map(|x| f.s(&x));
    let facing = match &f.eye {
        None => dot(&normal, &f.n),
        Some(eye) => {
            if js_min(js_min(s[0], s[1]), s[2]) < NEAR_EYE {
                return None;
            }
            let d = sub(&scale(&add(&v[0], &add(&v[1], &v[2])), 1.0 / 3.0), eye);
            dot(&normal, &d) / length(&d)
        }
    };
    Some(Seen { uv: v.map(|x| f.uv(&x)), s, facing, eye: f.eye.is_some(), normal })
}

fn finite3(p: &Vec3) -> bool {
    p.iter().all(|x| x.is_finite())
}

/// The same of a triangle of a wall: the face and the triangle of it.
#[derive(Clone)]
struct FTri {
    face: u32,
    tri: u32,
    t: Rc<Tri3>,
    q: Rc<Seen>,
}

impl FTri {
    fn id(&self) -> (u32, u32) {
        (self.face, self.tri)
    }

    fn pos(&self, i: usize) -> &Vec3 {
        &self.t.v[i].pos
    }
}

fn tris_of(f: &Frame, faces: &[WFace]) -> Vec<FTri> {
    let all = faces.iter().enumerate().flat_map(|(i, x)| x.tris.iter().enumerate().map(move |(j, t)| (i as u32, j as u32, t)));
    all.filter_map(|(face, tri, t)| Some(FTri { face, tri, t: t.clone(), q: Rc::new(seen(f, &t.pos())?) })).collect()
}

/// A point as the original's key of its text: -0 is 0.
type PosKey = [u64; 3];

fn pos_key(p: &Vec3) -> PosKey {
    p.map(|x| (x + 0.0).to_bits())
}

/// Points hand to hand within WELD_FT, each group known by its first.
struct Welds {
    pts: Vec<Vec3>,
    at: HashMap<PosKey, u32>,
    up: Vec<u32>,
}

impl Welds {
    fn root(&mut self, mut i: u32) -> u32 {
        while self.up[i as usize] != i {
            let up = self.up[self.up[i as usize] as usize];
            self.up[i as usize] = up;
            i = up;
        }
        i
    }

    fn new(positions: impl Iterator<Item = Vec3>) -> Welds {
        let mut w = Welds { pts: vec![], at: HashMap::new(), up: vec![] };
        let mut cells: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
        for p in positions.filter(finite3) {
            let i = w.pts.len() as u32;
            match w.at.entry(pos_key(&p)) {
                Entry::Occupied(_) => continue,
                Entry::Vacant(e) => e.insert(i),
            };
            w.pts.push(p);
            w.up.push(i);
            let c = p.map(|x| (x / WELD_FT).floor() as i64);
            for step in 0..27 {
                let cell = [c[0] + step / 9 - 1, c[1] + step / 3 % 3 - 1, c[2] + step % 3 - 1];
                for o in cells.get(&cell).into_iter().flatten() {
                    if length(&sub(&w.pts[*o as usize], &p)) > WELD_FT {
                        continue;
                    }
                    let (x, y) = (w.root(*o), w.root(i));
                    w.up[x.max(y) as usize] = x.min(y);
                }
            }
            cells.entry(c).or_default().push(i);
        }
        w
    }

    fn one(&mut self, p: &Vec3) -> Vec3 {
        match self.at.get(&pos_key(p)).copied() {
            None => *p,
            Some(i) => {
                let r = self.root(i);
                self.pts[r as usize]
            }
        }
    }
}

/// The parts of one wall, their corners made one where they meet.
struct Body {
    parts: Vec<Arc<Part>>,
    name: String,
    faces: Vec<WFace>,
    /// Which of the parts each face is of.
    owner: Vec<u32>,
}

fn body_of(parts: Vec<Arc<Part>>, name: String) -> Body {
    let mut one = Welds::new(parts.iter().filter_map(|p| mesh_of(p)).flat_map(|m| m.shape.pos.view().iter().copied()));
    let (mut faces, mut owner) = (vec![], vec![]);
    for (i, p) in parts.iter().enumerate() {
        let Some(m) = mesh_of(p) else { continue };
        let blocks: Vec<Rc<[u8]>> = (0..m.attrs.blocks()).map(|b| Rc::from(m.attrs.block(b))).collect();
        let users = user_faces(m, faces.len() as u32);
        for f in 0..m.faces() {
            let tris = m.tris(f).map(|t| {
                let v = [0, 1, 2].map(|k| corner_of(m, 3 * t + k));
                let ps = [0, 1, 2].map(|k| one.one(&v[k].pos));
                if (0..3).all(|k| ps[k] == v[k].pos) {
                    return Rc::new(Tri3 { v, filed: None });
                }
                let w = [0, 1, 2].map(|k| Corner { pos: ps[k], ..v[k].clone() });
                Rc::new(Tri3 { v: w, filed: Some(Box::new(v)) })
            });
            faces.push(WFace { kind: m.kind(f), attr: blocks[m.attrs.block_of(f)].clone(), tris: tris.collect(), own: Some(faces.len() as u32), of: Some(users[f as usize]) });
            owner.push(i as u32);
        }
    }
    Body { parts, name, faces, owner }
}

fn bary(t: &[Vec2; 3], q: &Vec2) -> Vec3 {
    let d = turn(&t[0], &t[1], &t[2]);
    let (a, b) = (turn(&t[1], &t[2], q) / d, turn(&t[2], &t[0], q) / d);
    [a, b, 1.0 - a - b]
}

fn min3(b: &Vec3) -> f64 {
    js_min(js_min(b[0], b[1]), b[2])
}

fn holds(t: &[Vec2; 3], q: &Vec2, tol: f64) -> bool {
    min3(&bary(t, q)) >= -tol
}

impl Seen {
    /// The shares of the three corners at a point: along lines of sight the nearer ones count for more.
    fn shares(&self, q: &Vec2) -> Vec3 {
        let b = bary(&self.uv, q);
        if !self.eye {
            return b;
        }
        let w = [b[0] / self.s[0], b[1] / self.s[1], b[2] / self.s[2]];
        let sum = w[0] + w[1] + w[2];
        [w[0] / sum, w[1] / sum, w[2] / sum]
    }

    fn depth(&self, q: &Vec2) -> f64 {
        let b = self.shares(q);
        b[0] * self.s[0] + b[1] * self.s[1] + b[2] * self.s[2]
    }
}

/// How far out a sheet is at a point: by the triangle that holds it, or comes nearest to.
fn depth_at(sheet: &[FTri], q: &Vec2) -> f64 {
    let (mut best, mut s) = (f64::NEG_INFINITY, 0.0);
    for t in sheet {
        let m = min3(&bary(&t.q.uv, q));
        if m > best {
            best = m;
            s = t.q.depth(q);
            if m >= 0.0 {
                break;
            }
        }
    }
    s
}

/// Whether two triangles share a stretch of an edge.
fn touch(a: &FTri, b: &FTri) -> bool {
    // Far apart they can't: an edge of `a` with a corner of `b` within 1e-4 of its line, over the edge itself.
    let apart = |k: usize| {
        let ends = |t: &FTri| (js_min(js_min(t.pos(0)[k], t.pos(1)[k]), t.pos(2)[k]), js_max(js_max(t.pos(0)[k], t.pos(1)[k]), t.pos(2)[k]));
        let ((lo, hi), (lo2, hi2)) = (ends(a), ends(b));
        lo2 > hi + 1e-3 || hi2 < lo - 1e-3
    };
    if (0..3).any(apart) {
        return false;
    }
    for i in 0..3 {
        let p = a.pos(i);
        let d = sub(a.pos((i + 1) % 3), p);
        let l = length(&d);
        if !(l > 0.0) {
            continue;
        }
        let e = scale(&d, 1.0 / l);
        for j in 0..3 {
            let (c, g) = (sub(b.pos(j), p), sub(b.pos((j + 1) % 3), p));
            let (x, y) = (dot(&c, &e), dot(&g, &e));
            if js_min(js_max(x, y), l) - js_max(js_min(x, y), 0.0) <= 1e-4 {
                continue;
            }
            if length(&sub(&c, &scale(&e, x))) <= 1e-4 && length(&sub(&g, &scale(&e, y))) <= 1e-4 {
                return true;
            }
        }
    }
    false
}

/// The triangles of `from` reached from the seeds over shared edges, by their places, and whether a corner of over 60 degrees stopped it.
fn joined(from: &[FTri], seeds: &[usize]) -> (Vec<usize>, bool) {
    let corner_cos = cos((60.0 * PI) / 180.0);
    let mut done = vec![false; from.len()];
    let mut out = vec![];
    for s in seeds {
        if !std::mem::replace(&mut done[*s], true) {
            out.push(*s);
        }
    }
    let mut queue = seeds.to_vec();
    let mut cornered = false;
    while let Some(t) = queue.pop() {
        for x in 0..from.len() {
            if done[x] || !touch(&from[t], &from[x]) {
                continue;
            }
            if dot(&from[t].q.normal, &from[x].q.normal) < corner_cos {
                cornered = true;
                continue;
            }
            done[x] = true;
            out.push(x);
            queue.push(x);
        }
    }
    (out, cornered)
}

// ------------------------------------------------------------------ cutting

/// A point of the cut: a corner of the wall, or a new one. `key` tells it from the others of its cut.
#[derive(Clone, Copy)]
struct Node {
    key: i32,
    pos: Vec3,
    uv: Vec2,
}

struct Piece {
    cls: Option<Cls>,
    nodes: [Node; 3],
    t: Rc<Tri3>,
    attr: Rc<[u8]>,
}

struct Cut {
    faces: Vec<WFace>,
    owner: Vec<u32>,
    pieces: Vec<Piece>,
}

fn lerp_vec(b: f64, c: f64, x: &Vec3, y: &Vec3, z: &Vec3) -> Vec3 {
    [0, 1, 2].map(|k| x[k] + b * (y[k] - x[k]) + c * (z[k] - x[k]))
}

/// A corner's trailer by its shares of three: the blend of what they store where their fields are the same ones, else the nearest's.
fn mix_extra(b: &Vec3, e: [&[u8]; 3]) -> Vec<u8> {
    if e[1] == e[0] && e[2] == e[0] {
        return e[0].to_vec();
    }
    let k = (1..3).fold(0, |k, i| if b[i] > b[k] { i } else { k });
    let mut out = e[k].to_vec();
    if out.is_empty() || !e.iter().all(|x| x.len() == out.len() && x[0] == out[0]) {
        return out;
    }
    let sum = |read: &dyn Fn(&[u8]) -> f64| (0..3).fold(0.0, |s, i| s + b[i] * read(e[i]));
    let mut at = 1;
    let floats = 2 * usize::from(out[0] & 0x02 != 0) + usize::from(out[0] & 0x04 != 0);
    for _ in 0..floats {
        if at + 4 > out.len() {
            return out;
        }
        let x = sum(&|e| f64::from(f32::from_be_bytes([e[at], e[at + 1], e[at + 2], e[at + 3]])));
        out[at..at + 4].copy_from_slice(&(x as f32).to_be_bytes());
        at += 4;
    }
    if out[0] & 0x10 != 0 {
        at += 1;
        while at + 2 <= out.len() {
            let x = sum(&|e| f64::from(u16::from_be_bytes([e[at], e[at + 1]])));
            out[at..at + 2].copy_from_slice(&(js_max(0.0, js_min(65535.0, js_round(x))) as u16).to_be_bytes());
            at += 2;
        }
    }
    out
}

/// The corner a triangle has at a point of it.
fn vertex_on(t: &FTri, pos: &Vec3, q: &Vec2) -> Corner {
    let b = t.q.shares(q);
    let v = &t.t.v;
    let uv = [0, 1].map(|i| fround(b[0] * v[0].uv[i] + b[1] * v[1].uv[i] + b[2] * v[2].uv[i]));
    let mut normal = v[0].normal;
    if v[1].normal != normal || v[2].normal != normal {
        let m = lerp_vec(b[1], b[2], &v[0].normal, &v[1].normal, &v[2].normal);
        let l = length(&m);
        if l > 1e-9 {
            normal = scale(&m, 1.0 / l);
        }
    }
    Corner { pos: *pos, uv, normal, extra: mix_extra(&b, [&v[0].extra, &v[1].extra, &v[2].extra]) }
}

/// Whether two triangles look like one flat face: in one plane, with one attribute block, and the second's corners as the first would have them there.
fn same_look(a: &FTri, b: &FTri, faces: &[WFace]) -> bool {
    if faces[a.face as usize].attr != faces[b.face as usize].attr || dot(&a.q.normal, &b.q.normal) < 1.0 - 1e-9 {
        return false;
    }
    if b.t.v.iter().any(|x| dot(&sub(&x.pos, a.pos(0)), &a.q.normal).abs() > 1e-5) {
        return false;
    }
    b.t.v.iter().zip(&b.q.uv).all(|(x, uv)| {
        let want = vertex_on(a, &x.pos, uv);
        (want.uv[0] - x.uv[0]).abs() < 1e-5
            && (want.uv[1] - x.uv[1]).abs() < 1e-5
            && dot(&want.normal, &x.normal) > 1.0 - 1e-9
            && a.t.v[0].extra.len() == x.extra.len()
            && a.t.v.iter().all(|y| y.extra.iter().zip(&x.extra).all(|(p, q)| p == q))
    })
}

/// An edge of the wall with the points the cut puts on it, each with how far along it is.
struct Edge {
    a: u32,
    b: u32,
    on: Vec<(f64, u32)>,
}

/// The cut's points, and the wall's edges among them.
struct Net {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    edge_at: HashMap<(u32, u32), usize>,
}

impl Net {
    fn node(&mut self, pos: Vec3, uv: Vec2) -> u32 {
        self.nodes.push(Node { key: self.nodes.len() as i32, pos, uv });
        self.nodes.len() as u32 - 1
    }

    fn edge(&mut self, p: u32, q: u32) -> usize {
        let (a, b) = (p.min(q), p.max(q));
        *self.edge_at.entry((a, b)).or_insert_with(|| {
            self.edges.push(Edge { a, b, on: vec![] });
            self.edges.len() - 1
        })
    }

    fn uv(&self, n: u32) -> &Vec2 {
        &self.nodes[n as usize].uv
    }

    /// The point a share `t` along an edge: one there already within the snap, or a new one.
    fn on_edge(&mut self, f: &Frame, e: usize, t: f64) -> u32 {
        let Edge { a, b, ref on } = self.edges[e];
        let uv = lerp2(self.uv(a), self.uv(b), t);
        if let Some(n) = [a, b].into_iter().chain(on.iter().map(|x| x.1)).find(|n| apart2(self.uv(*n), &uv) <= CUT_SNAP_FT) {
            return n;
        }
        let (pa, pb) = (self.nodes[a as usize].pos, self.nodes[b as usize].pos);
        let k = match f.eye {
            None => t,
            Some(_) => (t * f.s(&pa)) / ((1.0 - t) * f.s(&pb) + t * f.s(&pa)),
        };
        let n = self.node(lerp(&pa, &pb, k), uv);
        self.edges[e].on.push((k, n));
        n
    }

    fn sorted_on(&self, e: usize) -> Vec<(f64, u32)> {
        let mut on = self.edges[e].on.clone();
        sort_by_first(&mut on);
        on
    }
}

fn root_of(group: &[usize], mut i: usize) -> usize {
    while group[i] != i {
        i = group[i];
    }
    i
}

/// A corner's axes in a triangle's plane: along its first side, and square to that.
fn axes_of(a: &Vec3, b: &Vec3, n: &Vec3) -> [Vec3; 2] {
    let d = sub(b, a);
    let ex = scale(&d, 1.0 / length(&d));
    [ex, cross(n, &ex)]
}

/// Cuts a sheet of a wall's triangles along the lines: the pieces, each with what it is of the shapes, and the wall without those that are open.
fn cut_faces(f: &Frame, faces: &[WFace], owner: &[u32], sheet: &[FTri], lines: &Lines, shapes: &[Shape], what: &str) -> Result<Cut, SohError> {
    let touched = split_at_corners(f, sheet, what)?;
    let mut net = Net { nodes: vec![], edges: vec![], edge_at: HashMap::new() };
    let mut corner_at: HashMap<PosKey, u32> = HashMap::new();
    let tri_nodes: Vec<[u32; 3]> = touched
        .iter()
        .map(|t| [0, 1, 2].map(|i| *corner_at.entry(pos_key(t.pos(i))).or_insert_with(|| net.node(*t.pos(i), t.q.uv[i]))))
        .collect();
    let corners = net.nodes.len() as u32;
    for t in &tri_nodes {
        for i in 0..3 {
            if t[i] != t[(i + 1) % 3] {
                net.edge(t[i], t[(i + 1) % 3]);
            }
        }
    }
    // Each point of the lines: a corner or edge near enough, or a new point in a face; none past the sheet.
    let mut placed: Vec<Option<u32>> = Vec::with_capacity(lines.pts.len());
    for p in &lines.pts {
        if let Some(c) = (0..corners).rev().find(|c| apart2(net.uv(*c), p) <= CUT_SNAP_FT) {
            placed.push(Some(c));
            continue;
        }
        let mut hit: Option<(usize, f64, f64)> = None;
        for (i, e) in net.edges.iter().enumerate() {
            let (d, t) = seg_dist(net.uv(e.a), net.uv(e.b), p);
            if d <= CUT_SNAP_FT && hit.is_none_or(|h| d < h.1) {
                hit = Some((i, d, t));
            }
        }
        if let Some((e, _, t)) = hit {
            placed.push(Some(net.on_edge(f, e, t)));
            continue;
        }
        placed.push(touched.iter().find(|x| holds(&x.q.uv, p, 1e-9)).map(|t| {
            let b = t.q.shares(p);
            net.node(lerp_vec(b[1], b[2], t.pos(0), t.pos(1), t.pos(2)), *p)
        }));
    }
    // Along each line, the points on it in order.
    let mut runs: Vec<Vec<u32>> = vec![];
    for [i, j] in &lines.segs {
        let (a, b) = (&lines.pts[*i as usize], &lines.pts[*j as usize]);
        let mut run: Vec<(f64, u32)> = vec![];
        let push = |run: &mut Vec<(f64, u32)>, t: f64, n: u32| {
            if !run.iter().any(|r| r.1 == n) {
                run.push((t, n));
            }
        };
        for (t, n) in [(0.0, placed[*i as usize]), (1.0, placed[*j as usize])] {
            if let Some(n) = n {
                push(&mut run, t, n);
            }
        }
        for c in 0..corners {
            let (d, t) = seg_dist(a, b, net.uv(c));
            if d <= CUT_SNAP_FT && t > 0.0 && t < 1.0 {
                push(&mut run, t, c);
            }
        }
        for e in 0..net.edges.len() {
            let Some([x, y]) = crossing(a, b, net.uv(net.edges[e].a), net.uv(net.edges[e].b)) else { continue };
            if x > 0.0 && x < 1.0 && (0.0..=1.0).contains(&y) {
                let n = net.on_edge(f, e, y);
                push(&mut run, x, n);
            }
        }
        sort_by_first(&mut run);
        runs.push(run.into_iter().map(|r| r.1).collect());
    }
    // Triangles that look like one flat face are cut as one, but not over the outline of a joined one.
    let of = |t: usize| faces[touched[t].face as usize].of;
    let mut group: Vec<usize> = (0..touched.len()).collect();
    let mut by_edge: JsMap<(u32, u32), Vec<usize>> = JsMap::new();
    for (i, t) in tri_nodes.iter().enumerate() {
        for j in 0..3 {
            let (p, q) = (t[j], t[(j + 1) % 3]);
            by_edge.get_or_set((p.min(q), p.max(q)), Vec::new).push(i);
        }
    }
    for ts in by_edge.values() {
        let &[a, b] = &ts[..] else { continue };
        let (ra, rb) = (root_of(&group, a), root_of(&group, b));
        let same_owner = owner[touched[a].face as usize] == owner[touched[b].face as usize];
        let outline = of(a) != of(b) && [of(a), of(b)].iter().flatten().any(|x| x.joined);
        if ra != rb && same_owner && !outline && same_look(&touched[ra], &touched[b], faces) && same_look(&touched[a], &touched[b], faces) {
            group[rb] = ra;
        }
    }
    let mut groups: JsMap<usize, Vec<usize>> = JsMap::new();
    for i in 0..touched.len() {
        groups.get_or_set(root_of(&group, i), Vec::new).push(i);
    }
    let mut needed: HashSet<u32> = placed.iter().flatten().copied().chain(0..corners).collect();
    for e in &net.edges {
        if let Some([a, b]) = by_edge.get(&(e.a, e.b)).map(|l| &l[..]) {
            if root_of(&group, *a) == root_of(&group, *b) {
                continue;
            }
        }
        needed.extend(e.on.iter().map(|x| x.1));
    }
    let mut chains: Vec<[u32; 2]> = vec![];
    for run in &runs {
        let r: Vec<u32> = run.iter().copied().filter(|n| needed.contains(n)).collect();
        chains.extend(r.windows(2).map(|w| [w[0], w[1]]));
    }
    let on_line: HashSet<u32> = runs.iter().flatten().copied().collect();
    let mut pieces: Vec<Piece> = vec![];
    let mut kept: HashMap<u32, Vec<WFace>> = HashMap::new();
    for members in groups.values() {
        let first = &touched[members[0]];
        let one_of = of(members[0]).filter(|x| members.iter().all(|m| of(*m) == Some(*x)));
        let [ex, ey] = axes_of(first.pos(0), first.pos(1), &first.q.normal);
        let flat = |p: &Vec3| -> Vec2 { [dot(p, &ex), dot(p, &ey)] };
        let mut local: Vec<u32> = vec![];
        let mut index: HashMap<u32, u32> = HashMap::new();
        let mut idx = |n: u32| {
            *index.entry(n).or_insert_with(|| {
                local.push(n);
                local.len() as u32 - 1
            })
        };
        let mut segs: Vec<[u32; 2]> = vec![];
        let mut count: JsMap<usize, u32> = JsMap::new();
        for m in members {
            let t = &tri_nodes[*m];
            for j in 0..3 {
                *count.get_or_set(net.edge(t[j], t[(j + 1) % 3]), || 0) += 1;
            }
        }
        for (e, c) in count.iter() {
            let (a, b) = (net.edges[*e].a, net.edges[*e].b);
            let (ia, ib) = (idx(a), idx(b));
            if *c == 1 {
                let mut run = vec![ia];
                run.extend(net.sorted_on(*e).iter().map(|x| idx(x.1)));
                run.push(ib);
                segs.extend(run.windows(2).map(|w| [w[0], w[1]]));
            }
        }
        let held_by = |q: &Vec2, tol: f64| members.iter().position(|m| holds(&touched[*m].q.uv, q, tol));
        for [a, b] in &chains {
            let (p, q) = (net.uv(*a), net.uv(*b));
            if held_by(&[(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0], 1e-7).is_some() {
                segs.push([idx(*a), idx(*b)]);
            }
        }
        let given: Vec<Vec2> = local.iter().map(|n| flat(&net.nodes[*n as usize].pos)).collect();
        let lift = &first.q.normal;
        let level = dot(first.pos(0), lift);
        let uv_at = |q: &Vec2| f.uv(&add(&add(&scale(&ex, q[0]), &scale(&ey, q[1])), &scale(lift, level)));
        let thin_at = |a: &Vec2, b: &Vec2, c: &Vec2| {
            let l = js_max(js_max(apart2(b, a), apart2(c, b)), apart2(a, c));
            l > 0.0 && is_sliver(turn(a, b, c).abs() / l, l)
        };
        let free = |q: &Vec2, added: &[Vec2]| {
            held_by(&uv_at(q), 1e-9).is_some()
                && segs.iter().all(|[i, j]| seg_dist(&given[*i as usize], &given[*j as usize], q).0 > FAT_CLEAR_FT)
                && given.iter().chain(added).all(|p| apart2(p, q) > FAT_CLEAR_FT)
        };
        let mut fatten = Fatten { thin: Box::new(thin_at), keeps: Box::new(|q| held_by(&uv_at(q), 1e-9).is_some()), free: Box::new(free), most: given.len() as f64, work: None };
        let made = refine(&given, &segs, &format!("{what} (at the face near {})", at3(first.pos(0))), &mut fatten)?;
        drop(fatten);
        for q in &made.points[given.len()..] {
            let uv = uv_at(q);
            let t = &touched[members[held_by(&uv, 1e-9).unwrap_or(0)]];
            let b = t.q.shares(&uv);
            local.push(net.node(lerp_vec(b[1], b[2], t.pos(0), t.pos(1), t.pos(2)), uv));
        }
        let tris = &made.tris;
        let mut at: HashMap<(u32, u32), usize> = HashMap::new();
        for (i, t) in tris.iter().enumerate() {
            (0..3).for_each(|j| {
                at.insert((t[j], t[(j + 1) % 3]), i);
            });
        }
        let nodes = &net.nodes;
        let node = |k: u32| &nodes[local[k as usize] as usize];
        let area = |c: usize| area_of(&tris[c].map(|i| flat(&node(i).pos))).abs();
        let mean = |c: usize| third(&tris[c].map(|k| node(k).uv));
        let mut done = vec![false; tris.len()];
        for i in 0..tris.len() {
            if std::mem::replace(&mut done[i], true) {
                continue;
            }
            let (mut comp, mut queue) = (vec![], vec![i]);
            while let Some(c) = queue.pop() {
                comp.push(c);
                for j in 0..3 {
                    let (p, q) = (tris[c][j], tris[c][(j + 1) % 3]);
                    if made.fixed.contains(&(p.min(q), p.max(q))) {
                        continue;
                    }
                    if let Some(o) = at.get(&(q, p)) {
                        if !std::mem::replace(&mut done[*o], true) {
                            queue.push(*o);
                        }
                    }
                }
            }
            let big = comp.iter().fold(comp[0], |b, c| if area(*c) > area(b) { *c } else { b });
            let middle = mean(big);
            if held_by(&middle, 1e-9).is_none() {
                continue;
            }
            let cls = classify(shapes, &middle);
            for c in comp.into_iter().filter(|c| !(area(*c) < 1e-10)) {
                let ns = tris[c].map(|k| local[k as usize]);
                let src = &touched[members[held_by(&mean(c), 1e-7).unwrap_or(0)]];
                let v = ns.map(|n| {
                    for m in members {
                        if let Some(k) = tri_nodes[*m].iter().position(|x| *x == n) {
                            let t = &touched[*m].t;
                            let pos = if on_line.contains(&n) { t.v[k].pos } else { t.filed()[k].pos };
                            return Corner { pos, ..t.v[k].clone() };
                        }
                    }
                    let n = &nodes[n as usize];
                    vertex_on(src, &n.pos, &n.uv)
                });
                let forward = dot(&tri_normal(&[v[0].pos, v[1].pos, v[2].pos]), &first.q.normal) > 0.0;
                let [v0, v1, v2] = v;
                let v = if forward { [v0, v1, v2] } else { [v2, v1, v0] };
                let ns = if forward { ns } else { [ns[2], ns[1], ns[0]] };
                let t = Rc::new(Tri3 { v, filed: None });
                let attr = faces[first.face as usize].attr.clone();
                if cls.is_none_or(|c| c.kind == Kind::Rim) {
                    let home = members.iter().map(|m| touched[*m].face).fold(u32::MAX, u32::min);
                    kept.entry(home).or_default().push(one_tri(attr.clone(), t.clone(), one_of));
                }
                pieces.push(Piece { cls, nodes: ns.map(|n| nodes[n as usize]), t, attr });
            }
        }
    }
    // The triangles beside the sheet that share an edge the cut put points on take those points too.
    let mut added: HashMap<(PosKey, PosKey), Vec<(f64, Vec3)>> = HashMap::new();
    for (i, e) in net.edges.iter().enumerate().filter(|x| !x.1.on.is_empty()) {
        let key = |n: u32| pos_key(&net.nodes[n as usize].pos);
        added.insert((key(e.a), key(e.b)), net.sorted_on(i).into_iter().map(|(x, n)| (x, net.nodes[n as usize].pos)).collect());
    }
    let mine: HashSet<(u32, u32)> = sheet.iter().map(FTri::id).collect();
    let cut_faces: HashSet<u32> = sheet.iter().map(|t| t.face).collect();
    let mut out = Cut { faces: vec![], owner: vec![], pieces };
    for (i, face) in faces.iter().enumerate() {
        let i = i as u32;
        let mut beside: HashMap<usize, Vec<Rc<Tri3>>> = HashMap::new();
        if !added.is_empty() {
            for (j, t) in face.tris.iter().enumerate().filter(|(j, _)| !mine.contains(&(i, *j as u32))) {
                if let Some(split) = split_beside(t, &added, what)? {
                    beside.insert(j, split);
                }
            }
        }
        if !cut_faces.contains(&i) && beside.is_empty() {
            out.faces.push(face.clone());
        } else {
            for (j, t) in face.tris.iter().enumerate().filter(|(j, _)| !mine.contains(&(i, *j as u32))) {
                match beside.remove(&j) {
                    Some(l) => out.faces.extend(l.into_iter().map(|x| one_tri(face.attr.clone(), x, face.of))),
                    None => out.faces.push(one_tri(face.attr.clone(), t.clone(), face.of)),
                }
            }
        }
        out.faces.extend(kept.remove(&i).into_iter().flatten());
        out.owner.resize(out.faces.len(), owner[i as usize]);
    }
    Ok(out)
}

/// A triangle with the points the cut put on its edges, cut again; None when it has none.
fn split_beside(t: &Tri3, added: &HashMap<(PosKey, PosKey), Vec<(f64, Vec3)>>, what: &str) -> Result<Option<Vec<Rc<Tri3>>>, SohError> {
    let ks = [0, 1, 2].map(|k| pos_key(&t.v[k].pos));
    let mut ring: Vec<Corner> = vec![];
    let mut any = false;
    for k in 0..3 {
        let j = (k + 1) % 3;
        let (a, b) = (&t.v[k], &t.v[j]);
        ring.push(a.clone());
        let on: Vec<(f64, Vec3)> = match (added.get(&(ks[k], ks[j])), added.get(&(ks[j], ks[k]))) {
            (Some(ahead), _) => ahead.clone(),
            (None, Some(back)) => back.iter().rev().map(|(x, p)| (1.0 - x, *p)).collect(),
            (None, None) => continue,
        };
        for (x, pos) in on {
            any = true;
            let m = lerp(&a.normal, &b.normal, x);
            let l = length(&m);
            ring.push(Corner {
                pos,
                uv: [0, 1].map(|i| fround(a.uv[i] + x * (b.uv[i] - a.uv[i]))),
                normal: if a.normal == b.normal || !(l > 1e-9) { a.normal } else { scale(&m, 1.0 / l) },
                extra: mix_extra(&[1.0 - x, x, 0.0], [&a.extra, &b.extra, &a.extra]),
            });
        }
    }
    let nn = tri_normal(&t.pos());
    if !any || !finite3(&nn) {
        return Ok(None);
    }
    let [ex, ey] = axes_of(&t.v[0].pos, &t.v[1].pos, &nn);
    let flat: Vec<Vec2> = ring.iter().map(|v| [dot(&v.pos, &ex), dot(&v.pos, &ey)]).collect();
    let tris = triangulate(&flat, &closed(ring.len()), what)?.tris;
    let out = tris.into_iter().filter_map(|x| {
        let [p, q, r] = x.map(|k| ring[k as usize].pos);
        if !(length(&cross(&sub(&q, &p), &sub(&r, &p))) > 1e-10) {
            return None;
        }
        let x = if dot(&tri_normal(&[p, q, r]), &nn) > 0.0 { x } else { [x[2], x[1], x[0]] };
        Some(Rc::new(Tri3 { v: x.map(|k| ring[k as usize].clone()), filed: None }))
    });
    Ok(Some(out.collect()))
}

/// The sheet with the triangles beside it that look like one face with one of its own, so that a flat face is cut whole.
fn widened(all: Vec<FTri>, sheet: &[FTri], faces: &[WFace], owner: &[u32]) -> Vec<FTri> {
    let mut seen: HashSet<(u32, u32)> = sheet.iter().map(FTri::id).collect();
    let mut out = sheet.to_vec();
    let edge = |t: &FTri, i: usize| {
        let (p, q) = (pos_key(t.pos(i)), pos_key(t.pos((i + 1) % 3)));
        if p < q { (p, q) } else { (q, p) }
    };
    let mut by_edge: HashMap<(PosKey, PosKey), Vec<usize>> = HashMap::new();
    for (n, t) in all.iter().enumerate() {
        (0..3).for_each(|i| by_edge.entry(edge(t, i)).or_default().push(n));
    }
    for t in sheet {
        for i in 0..3 {
            for x in by_edge.get(&edge(t, i)).into_iter().flatten().map(|n| &all[*n]) {
                if !seen.contains(&x.id()) && owner[x.face as usize] == owner[t.face as usize] && same_look(t, x, faces) {
                    seen.insert(x.id());
                    out.push(x.clone());
                }
            }
        }
    }
    out
}

/// The sheet with each triangle parted at the corners of others that lie on its edges; without those of no width.
fn split_at_corners(f: &Frame, sheet: &[FTri], what: &str) -> Result<Vec<FTri>, SohError> {
    let mut corners: JsMap<PosKey, Vec3> = JsMap::new();
    for t in sheet {
        (0..3).for_each(|i| {
            corners.set(pos_key(t.pos(i)), *t.pos(i));
        });
    }
    let twice = |a: &Vec3, b: &Vec3, c: &Vec3| length(&cross(&sub(b, a), &sub(c, a)));
    let mut out = vec![];
    for t in sheet {
        let longest = (0..3).fold(f64::NEG_INFINITY, |m, i| js_max(m, length(&sub(t.pos((i + 1) % 3), t.pos(i)))));
        if twice(t.pos(0), t.pos(1), t.pos(2)) < WELD_FT * longest {
            continue;
        }
        let mut ring: Vec<(Corner, Corner)> = vec![];
        for i in 0..3 {
            let (a, b) = (t.pos(i), t.pos((i + 1) % 3));
            ring.push((t.t.v[i].clone(), t.t.filed()[i].clone()));
            let d = sub(b, a);
            let l2 = dot(&d, &d);
            let mut on: Vec<(f64, Vec3)> = vec![];
            for p in corners.values() {
                let k = dot(&sub(p, a), &d) / l2;
                if k > 0.0 && k < 1.0 && length(&sub(p, &lerp(a, b, k))) < WELD_FT && length(&sub(p, a)) > WELD_FT && length(&sub(p, b)) > WELD_FT {
                    on.push((k, *p));
                }
            }
            sort_by_first(&mut on);
            for (k, p) in on {
                let v = vertex_on(t, &p, &f.uv(&lerp(a, b, k)));
                ring.push((v.clone(), v));
            }
        }
        if ring.len() == 3 {
            out.push(t.clone());
            continue;
        }
        let [ex, ey] = axes_of(t.pos(0), t.pos(1), &t.q.normal);
        let flat: Vec<Vec2> = ring.iter().map(|x| [dot(&x.0.pos, &ex), dot(&x.0.pos, &ey)]).collect();
        for x in triangulate(&flat, &closed(ring.len()), what)?.tris {
            let [p, q, r] = x.map(|k| ring[k as usize].0.pos);
            if twice(&p, &q, &r) < 1e-7 {
                continue;
            }
            let x = if dot(&tri_normal(&[p, q, r]), &t.q.normal) > 0.0 { x } else { [x[2], x[1], x[0]] };
            let one = Tri3 { v: x.map(|k| ring[k as usize].0.clone()), filed: Some(Box::new(x.map(|k| ring[k as usize].1.clone()))) };
            if let Some(q) = seen(f, &one.pos()) {
                out.push(FTri { face: t.face, tri: t.tri, t: Rc::new(one), q: Rc::new(q) });
            }
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ the walls round the opening

/// A wall the window goes through: which way it faces, and the triangles of it the opening is in.
struct Wall {
    body: Rc<Body>,
    side: f64,
    sheet: Vec<FTri>,
}

fn wall_sheet(f: &Frame, body: &Rc<Body>, side: f64, shapes: &[Shape], rim: bool, mids: &[Vec2], from: &dyn Fn(usize) -> Option<f64>, reach: f64, what: &str, there: &dyn Fn() -> String) -> Result<Wall, SohError> {
    let name = &body.name;
    let all: Vec<FTri> = tris_of(f, &body.faces).into_iter().filter(|t| t.q.facing * side > FACING).collect();
    let mut sheet: JsSet<(u32, u32)> = JsSet::new();
    let mut held: HashMap<(u32, u32), FTri> = HashMap::new();
    for (w, s) in shapes.iter().enumerate() {
        let rim = s.rim.as_ref().filter(|_| rim);
        let outline = rim.unwrap_or(&s.opening);
        let grown = grow(outline, STRIP_FT);
        let need = if self_crosses(&grown) { outline } else { &grown };
        let b = box2(need);
        let over: Vec<FTri> = all.iter().filter(|t| meets(&b, &t.q.uv) && shared_area(&t.q.uv, need) > 1e-12).cloned().collect();
        let start = from(w);
        let mut seed = None;
        let mut best = f64::INFINITY;
        for (i, t) in over.iter().enumerate().filter(|x| holds(&x.1.q.uv, &mids[w], 1e-7)) {
            let d = t.q.depth(&mids[w]);
            let k = start.map_or_else(|| (d - f.plane()).abs(), |s| d - s);
            if k < -1e-4 || k >= best || (start.is_none() && k > reach) {
                continue;
            }
            best = k;
            seed = Some(i);
        }
        let which = if shapes.len() > 1 { format!("window {} of the row", w + 1) } else { "the opening".to_owned() };
        let Some(seed) = seed else {
            let at = at3(&f.point(&mids[w], f.plane()));
            return if start.is_none() || (f.eye.is_some() && side < 0.0) {
                let way = if side > 0.0 { "facing out" } else { "facing in" };
                no(what, format!("{name} has no face {way} at {at} {}{}", where_from(f, reach), there()))
            } else {
                no(what, format!("there is no skin of {name} outside the wall at {at}, looking along ({}){}", f.n.map(f2).join(", "), there()))
            };
        };
        let (mine, cornered) = joined(&over, &[seed]);
        let area = area_of(need);
        let covered = mine.iter().fold(0.0, |x, i| x + shared_area(&over[*i].q.uv, need));
        let tol = COVER_TOL * js_max(1.0, area);
        if covered < area - tol {
            let framed = if rim.is_some() { " with its frame" } else { "" };
            let how = if cornered { format!("crosses a corner of {name}") } else { format!("runs off {name}'s {}, or round one of its corners", if side > 0.0 { "skin" } else { "wall" }) };
            let short = if area - covered < 0.05 { format!(", {} ft² short", to_precision(area - covered, 1)) } else { String::new() };
            let hint = Some(there()).filter(|t| !t.is_empty()).unwrap_or_else(|| "; make it smaller or move it".to_owned());
            return no(what, format!("{which}{framed} {how} ({} of its {} ft² is on it{short}){hint}", f2(covered), f2(area)));
        }
        if covered > area + tol {
            return no(what, format!("{name} has doubled or folded faces where {which} would be ({} ft² of them over its {} ft²)", f2(covered), f2(area)));
        }
        for t in mine.iter().map(|i| &over[*i]).filter(|t| shared_area(&t.q.uv, outline) > 1e-12) {
            sheet.add(t.id());
            held.entry(t.id()).or_insert_with(|| t.clone());
        }
    }
    Ok(Wall { body: body.clone(), side, sheet: sheet.iter().filter_map(|id| held.remove(id)).collect() })
}

fn where_from(f: &Frame, reach: f64) -> String {
    if f.eye.is_some() { "on the line there from the eye".to_owned() } else { format!("(within {} ft along the window's direction)", to_js_string(reach)) }
}

/// A part's meshes, in every state.
fn shown_meshes(p: &Part) -> Vec<&Arc<Mesh>> {
    match mesh_of(p) {
        Some(m) => vec![m],
        None => decode_state_meshes(p).ok().flatten().map_or(vec![], |b| b.meshes.iter().map(|m| &m.mesh).collect()),
    }
}

/// Whether a part can hide something or be in a window's way.
fn is_seen(p: &Part) -> bool {
    const LEFT_OUT: &[u8] = &[EMPIRE_NAME, SHIP_NAME, CAPT_NAME, BERTH_NAME, DOOR_JIG, WINDOW_JIG, LAUNCH_TUBE_JIG, CUTTING_JIG, DECAL_JIG, SKETCH, SITE, BUILD_ZONE, DECAL];
    !LEFT_OUT.contains(&p.ty) && !matches!(part_family(p.ty), None | Some(Family::Void | Family::Path | Family::Fence | Family::Barrier | Family::Icon | Family::Console | Family::Post))
}

/// What of a triangle is before the eye.
fn before_eye(f: &Frame, t: &[Vec3; 3]) -> Vec<[Vec3; 3]> {
    if f.eye.is_none() {
        return vec![*t];
    }
    let s = t.map(|p| f.s(&p) - 2.0 * NEAR_EYE);
    if min3(&s) >= 0.0 {
        return vec![*t];
    }
    let mut ring = vec![];
    for i in 0..3 {
        let j = (i + 1) % 3;
        if s[i] >= 0.0 {
            ring.push(t[i]);
        }
        if (s[i] >= 0.0) != (s[j] >= 0.0) {
            ring.push(lerp(&t[i], &t[j], s[i] / (s[i] - s[j])));
        }
    }
    (2..ring.len()).map(|k| [ring[0], ring[k - 1], ring[k]]).collect()
}

/// The part of a triangle within a column of the opening, as (u, v, depth).
fn clip_to_column(t: &Seen, piece: &[Vec2; 3], eps: f64) -> Vec<Vec3> {
    let mut q: Vec<Vec3> = (0..3).map(|i| [t.uv[i][0], t.uv[i][1], if t.eye { 1.0 / t.s[i] } else { t.s[i] }]).collect();
    for (a, b) in sides(piece) {
        let l = apart2(b, a);
        let h = |p: &Vec3| turn(a, b, &[p[0], p[1]]) / l - eps;
        let mut out = vec![];
        for j in 0..q.len() {
            let (p, r) = (&q[j], &q[(j + 1) % q.len()]);
            let (x, y) = (h(p), h(r));
            if x >= 0.0 {
                out.push(*p);
            }
            if (x >= 0.0) != (y >= 0.0) {
                out.push(lerp(p, r, x / (x - y)));
            }
        }
        q = out;
    }
    if t.eye {
        q.iter_mut().for_each(|x| x[2] = 1.0 / x[2]);
    }
    q
}

/// The outlines something may be in the way of, in convex pieces, and the box round each.
struct Columns2 {
    pieces: Vec<Vec<[Vec2; 3]>>,
    boxes: Vec<Box2>,
}

impl Columns2 {
    fn new<'o>(outlines: impl Iterator<Item = &'o Vec<Vec2>>, what: &str) -> Result<Columns2, SohError> {
        let mut out = Columns2 { pieces: vec![], boxes: vec![] };
        for o in outlines {
            out.pieces.push(convex_pieces(o, what)?);
            out.boxes.push(box2(o));
        }
        Ok(out)
    }

    /// Whether a mesh's box, seen straight on, misses every outline: then each of its triangles does.
    fn misses(&self, f: &Frame, m: &Arc<Mesh>) -> bool {
        let Some(b) = face_list_extents(m).filter(|_| f.eye.is_none()) else { return false };
        let corners: Vec<Vec2> = (0..8).map(|c| f.uv(&[0, 1, 2].map(|k| if c >> k & 1 == 1 { b.max[k] } else { b.min[k] }))).collect();
        let c = box2(&corners);
        self.boxes.iter().all(|b| c[1] < b[0] - 1e-3 || c[0] > b[1] + 1e-3 || c[3] < b[2] - 1e-3 || c[2] > b[3] + 1e-3)
    }
}

type Depth<'a> = &'a dyn Fn(&Vec2) -> f64;

fn in_the_way(d: &Design, f: &Frame, columns: &Columns2, depth_in: Depth<'_>, depth_out: Depth<'_>, near_in: f64, near_out: f64, skip: &HashSet<PartId>) -> Option<(Arc<Part>, Vec3)> {
    for (_, p) in live(d).filter(|(_, p)| !skip.contains(&p.id) && is_seen(p)) {
        for m in shown_meshes(p).into_iter().filter(|m| !columns.misses(f, m)) {
            for t in mesh_tris(m).flat_map(|t| before_eye(f, &t)).filter_map(|t| seen(f, &t)) {
                for (pieces, _) in columns.pieces.iter().zip(&columns.boxes).filter(|x| meets(x.1, &t.uv)) {
                    for piece in pieces {
                        let q = clip_to_column(&t, piece, 1e-3);
                        let below = |x: &Vec3| x[2] < depth_in(&[x[0], x[1]]) - near_in;
                        let above = |x: &Vec3| x[2] > depth_out(&[x[0], x[1]]) + near_out;
                        if q.iter().all(below) || q.iter().all(above) {
                            continue;
                        }
                        let x = q.iter().find(|x| !below(x) && !above(x)).unwrap_or(&q[0]);
                        return Some((p.clone(), f.point(&[x[0], x[1]], x[2])));
                    }
                }
            }
        }
    }
    None
}

// ------------------------------------------------------------------ what is made: linings, glass, frames and bars

/// A corner of a face to be made.
type Spot = (Vec3, Vec2);

fn facing_tri(c: [Spot; 3], facing: &Vec3, attr: &Rc<[u8]>) -> Option<WFace> {
    let at = c.map(|x| x.0);
    let n = tri_normal(&at);
    if !finite3(&n) || length(&cross(&sub(&at[1], &at[0]), &sub(&at[2], &at[0]))) < 1e-12 {
        return None;
    }
    let c = if dot(&n, facing) >= 0.0 { c } else { [c[2], c[1], c[0]] };
    let normal = tri_normal(&c.map(|x| x.0));
    Some(tri_face(c.map(|(pos, uv)| Corner { pos, uv: uv.map(fround), normal, extra: vec![0] }), attr))
}

/// Which way what is made stands off the skin at each point: one way for all, or for an opening along lines of sight the mean of the faces there.
struct Stand {
    m: Vec3,
    sum: HashMap<i32, Vec3>,
}

impl Stand {
    fn new(f: &Frame, pieces: &[Piece], side: f64) -> Stand {
        let mut sum: HashMap<i32, Vec3> = HashMap::new();
        for p in pieces.iter().filter(|_| f.eye.is_some()) {
            let n = scale(&tri_normal(&p.t.pos()), side);
            for x in &p.nodes {
                let s = sum.entry(x.key).or_default();
                *s = add(s, &n);
            }
        }
        Stand { m: f.m, sum }
    }

    fn at(&self, n: &Node) -> Vec3 {
        self.sum.get(&n.key).filter(|m| length(m) > 1e-6).map_or(self.m, unit_recip)
    }
}

type Is<'a> = &'a dyn Fn(&Cls) -> bool;

/// The edges round the pieces of a kind.
fn rim_edges(pieces: &[Piece], is: Is<'_>) -> Vec<[Node; 2]> {
    let mut dir: JsMap<(i32, i32), [Node; 2]> = JsMap::new();
    for p in pieces.iter().filter(|p| p.cls.as_ref().is_some_and(is)) {
        for j in 0..3 {
            let (a, b) = (p.nodes[j], p.nodes[(j + 1) % 3]);
            if dir.delete(&(b.key, a.key)).is_none() {
                dir.set((a.key, b.key), [a, b]);
            }
        }
    }
    dir.values().copied().collect()
}

/// The one edge round an opening, counterclockwise.
fn loop_of(pieces: &[Piece], is: Is<'_>, what: &str) -> Result<Vec<Node>, Halt> {
    let edges = rim_edges(pieces, is);
    let next: HashMap<i32, Node> = edges.iter().map(|[a, b]| (a.key, *b)).collect();
    let mut round = vec![];
    let mut n = edges.first().map(|e| e[0]);
    for _ in 0..edges.len() {
        let Some(x) = n else { break };
        round.push(x);
        n = next.get(&x.key).copied();
    }
    if edges.is_empty() || next.len() != edges.len() || n.map(|x| x.key) != round.first().map(|x| x.key) {
        return Err(Halt::BadCut(SohError::new(format!("{what}: the wall there doesn't make one clean edge round the opening (its faces overlap or don't meet)"))));
    }
    if area_of(&round.iter().map(|x| x.uv).collect::<Vec<_>>()) < 0.0 {
        round.reverse();
    }
    Ok(round)
}

/// A point of an opening's edge, by how far round it is.
#[derive(Clone, Copy)]
struct Round {
    t: f64,
    node: Node,
}

/// A loop's points by how far round the outline each is, measured along `by`, from the one nearest its start on.
fn along(outline: &[Vec2], by: &[Vec2], round: &[Node]) -> Vec<Round> {
    let mut total = 0.0;
    let mut starts = Vec::with_capacity(by.len());
    for (p, q) in sides(by) {
        starts.push(total);
        total += apart2(q, p);
    }
    let mut ts: Vec<Round> = round
        .iter()
        .map(|node| {
            let (mut best, mut t) = (f64::INFINITY, 0.0);
            for (i, (p, q)) in sides(outline).enumerate() {
                let d = [q[0] - p[0], q[1] - p[1]];
                let l = hypot2(d[0], d[1]);
                let k = if l > 1e-9 { js_max(0.0, js_min(1.0, ((node.uv[0] - p[0]) * d[0] + (node.uv[1] - p[1]) * d[1]) / (l * l))) } else { 0.0 };
                let r = hypot2(p[0] + k * d[0] - node.uv[0], p[1] + k * d[1] - node.uv[1]);
                if r < best - 1e-12 {
                    best = r;
                    t = starts[i] + k * apart2(&by[(i + 1) % by.len()], &by[i]);
                }
            }
            Round { t: if t > total - 1e-6 { 0.0 } else { t }, node: *node }
        })
        .collect();
    let first = (0..ts.len()).fold(0, |b, i| if ts[i].t < ts[b].t { i } else { b });
    ts.rotate_left(first);
    ts
}

/// The faces between the two edges of a hole, walked round together: `a` on the inner wall, `b` on the skin.
struct Strip<'a> {
    f: &'a Frame,
    a: Vec<Round>,
    b: Vec<Round>,
}

impl Strip<'_> {
    fn left_of(&self, p: &Node, q: &Node) -> Vec3 {
        cross(&self.f.line(&lerp2(&p.uv, &q.uv, 0.5)), &sub(&q.pos, &p.pos))
    }

    fn side(&self, i: usize, j: usize, step_a: bool) -> (&Node, &Node) {
        if step_a { (&self.a[i].node, &self.a[i + 1].node) } else { (&self.b[j].node, &self.b[j + 1].node) }
    }

    /// How squarely the next face would look into the hole.
    fn square(&self, i: usize, j: usize, step_a: bool) -> f64 {
        let (p, q) = self.side(i, j, step_a);
        let across = if step_a { &self.b[j] } else { &self.a[i] };
        let n = cross(&sub(&q.pos, &p.pos), &sub(&across.node.pos, &p.pos));
        let l = self.left_of(p, q);
        let ll = length(&n) * length(&l);
        if ll > 1e-12 { (if step_a { 1.0 } else { -1.0 } * dot(&n, &l)) / ll } else { 1.0 }
    }

    fn walk(steps: &[bool], mut each: impl FnMut(usize, usize, bool)) {
        let (mut i, mut j) = (0, 0);
        for step_a in steps {
            each(i, j, *step_a);
            if *step_a {
                i += 1;
            } else {
                j += 1;
            }
        }
    }

    fn folds(&self, steps: &[bool], sign: f64) -> usize {
        let mut n = 0;
        Self::walk(steps, |i, j, s| n += usize::from(sign * self.square(i, j, s) < 0.05));
        n
    }

    /// Which edge to step along each time: by how far round each is, unless that folds a face over and the shortest way across doesn't.
    fn steps(&self) -> Vec<bool> {
        let (na, nb) = (self.a.len(), self.b.len());
        let mut steps = vec![];
        let (mut i, mut j) = (0, 0);
        while i + 1 < na || j + 1 < nb {
            let step_a = j + 1 >= nb || (i + 1 < na && self.a[i + 1].t <= self.b[j + 1].t);
            steps.push(step_a);
            if step_a {
                i += 1;
            } else {
                j += 1;
            }
        }
        let mut sum = 0.0;
        Self::walk(&steps, |i, j, s| sum += js_sign(self.square(i, j, s)));
        let sign = if sum < 0.0 { -1.0 } else { 1.0 };
        let folds = self.folds(&steps, sign);
        if folds == 0 || na * nb >= 200_000 {
            return steps;
        }
        let mut cost = vec![f64::INFINITY; na * nb];
        let mut by_a = vec![false; na * nb];
        cost[0] = 0.0;
        let step = |i: usize, j: usize, step_a: bool| {
            let (p, q) = if step_a { (&self.a[i + 1], &self.b[j]) } else { (&self.a[i], &self.b[j + 1]) };
            let d = sub(&p.node.pos, &q.node.pos);
            (if sign * self.square(i, j, step_a) < 0.05 { 1e9 } else { 0.0 }) + dot(&d, &d)
        };
        for i in 0..na {
            for j in 0..nb {
                let c = cost[i * nb + j];
                for (step_a, to) in [(true, (i + 1 < na).then_some((i + 1) * nb + j)), (false, (j + 1 < nb).then_some(i * nb + j + 1))] {
                    let Some(to) = to else { continue };
                    let next = c + step(i, j, step_a);
                    if next < cost[to] {
                        cost[to] = next;
                        by_a[to] = step_a;
                    }
                }
            }
        }
        let mut best = vec![];
        let (mut i, mut j) = (na - 1, nb - 1);
        while i > 0 || j > 0 {
            let step_a = by_a[i * nb + j];
            best.push(step_a);
            if step_a {
                i -= 1;
            } else {
                j -= 1;
            }
        }
        best.reverse();
        if self.folds(&best, sign) < folds { best } else { steps }
    }
}

/// The faces lining the hole from the inner wall's edge to the skin's, with a straight lip at the skin where the jamb is splayed.
fn lining(f: &Frame, outline: &[Vec2], inner_outline: &[Vec2], inner: &[Node], outer_skin: &[Node], lip: f64, stand: &Stand, per_ft: f64, attr: &Rc<[u8]>) -> Vec<WFace> {
    let mut out = vec![];
    let outer: Vec<Node> = match lip > 0.0 {
        true => outer_skin.iter().enumerate().map(|(i, n)| Node { key: -1 - i as i32, pos: sub(&n.pos, &scale(&stand.at(n), lip)), uv: n.uv }).collect(),
        false => outer_skin.to_vec(),
    };
    let total = sides(outline).fold(0.0, |t, (p, q)| t + apart2(q, p));
    let closed = |mut l: Vec<Round>| {
        l.push(Round { t: total, node: l[0].node });
        l
    };
    let strip = Strip { f, a: closed(along(inner_outline, outline, inner)), b: closed(along(outline, outline, &outer)) };
    let b = &strip.b;
    let depth = |x: &Round| {
        if lip == 0.0 {
            return f.s(&x.node.pos);
        }
        let k = b.iter().position(|y| y.t >= x.t).map_or(0, |i| i.saturating_sub(1));
        let (p, q) = (&b[k], &b[(k + 1).min(b.len() - 1)]);
        let at = lerp(&p.node.pos, &q.node.pos, if q.t > p.t { js_max(0.0, js_min(1.0, (x.t - p.t) / (q.t - p.t))) } else { 0.0 });
        f.s(&at) - length(&sub(&x.node.pos, &at))
    };
    let on_a = |x: &Round| -> Spot { (x.node.pos, [x.t * per_ft, depth(x) * per_ft]) };
    let on_b = |x: &Round| -> Spot { (x.node.pos, [x.t * per_ft, f.s(&x.node.pos) * per_ft]) };
    if lip > 0.0 {
        let up = |x: &Round| -> Spot {
            let pos = outer_skin[(-1 - x.node.key) as usize].pos;
            (pos, [x.t * per_ft, f.s(&pos) * per_ft])
        };
        for w in b.windows(2) {
            let (p, q) = (&w[0], &w[1]);
            let left = strip.left_of(&p.node, &q.node);
            out.extend([[up(p), up(q), on_b(q)], [up(p), on_b(q), on_b(p)]].into_iter().filter_map(|c| facing_tri(c, &left, attr)));
        }
    }
    let a = &strip.a;
    Strip::walk(&strip.steps(), |i, j, step_a| {
        let c = if step_a { [on_a(&a[i]), on_a(&a[i + 1]), on_b(&b[j])] } else { [on_a(&a[i]), on_b(&b[j + 1]), on_b(&b[j])] };
        let (p, q) = strip.side(i, j, step_a);
        out.extend(facing_tri(c, &strip.left_of(p, q), attr));
    });
    out
}

/// The pieces again, `off` from where they are, turned round with `flip`. `smooth` has other normals by place.
fn plate<'p>(stand: &Stand, pieces: impl Iterator<Item = &'p Piece>, off: f64, flip: bool, smooth: &HashMap<PosKey, Vec3>, attr_of: &dyn Fn(&Piece) -> Result<Rc<[u8]>, SohError>) -> Result<Vec<WFace>, SohError> {
    pieces
        .map(|p| {
            let v = [0, 1, 2].map(|i| {
                let x = &p.t.v[i];
                let normal = smooth.get(&pos_key(&p.nodes[i].pos)).copied().unwrap_or(x.normal);
                Corner {
                    pos: if off == 0.0 { x.pos } else { add(&x.pos, &scale(&stand.at(&p.nodes[i]), off)) },
                    uv: x.uv,
                    normal: if flip { scale(&normal, -1.0) } else { normal },
                    extra: x.extra.clone(),
                }
            });
            let [a, b, c] = v;
            Ok(tri_face(if flip { [c, b, a] } else { [a, b, c] }, &attr_of(p)?))
        })
        .collect()
}

/// The sides of a plate of the pieces of a kind, from one height off the skin to another.
fn skirt(f: &Frame, stand: &Stand, pieces: &[Piece], is: Is<'_>, from: &dyn Fn(&Node, &Node) -> f64, to: f64, per_ft: f64, attr: &Rc<[u8]>) -> Vec<WFace> {
    let mut out = vec![];
    for [a, b] in rim_edges(pieces, is) {
        let has = |p: &Piece, n: &Node| p.nodes.iter().any(|x| x.key == n.key);
        let p = pieces.iter().find(|x| x.cls.as_ref().is_some_and(is) && has(x, &a) && has(x, &b));
        let Some(c) = p.and_then(|p| p.nodes.iter().find(|x| x.key != a.key && x.key != b.key)) else { continue };
        let mut away = [b.uv[1] - a.uv[1], a.uv[0] - b.uv[0]];
        if away[0] * (c.uv[0] - a.uv[0]) + away[1] * (c.uv[1] - a.uv[1]) > 0.0 {
            away = [-away[0], -away[1]];
        }
        let face = add(&scale(&f.u, away[0]), &scale(&f.v, away[1]));
        let l = length(&sub(&b.pos, &a.pos)) * per_ft;
        let at = |n: &Node, s: f64, u: f64| -> Spot { (if s == 0.0 { n.pos } else { add(&n.pos, &scale(&stand.at(n), s)) }, [u, s * per_ft]) };
        let s0 = from(&a, &b);
        let q = [at(&a, s0, 0.0), at(&b, s0, l), at(&b, to, l), at(&a, to, 0.0)];
        out.extend([[q[0], q[1], q[2]], [q[0], q[2], q[3]]].into_iter().filter_map(|t| facing_tri(t, &face, attr)));
    }
    out
}

/// An attribute block with some settings changed: a paint color takes the theme's place, and a theme the color's.
fn attr_with(attr: &[u8], patch: &FaceAttr) -> Result<Rc<[u8]>, SohError> {
    let p = patch;
    let none = p.color_theme.is_none() && p.tex_index.is_none() && p.opacity.is_none() && p.paint.is_none();
    if none && p.reflectivity.is_none() && p.self_illumination.is_none() && p.shine.is_none() {
        return Ok(Rc::from(attr));
    }
    let a = decode_face_attr(attr)?;
    Ok(Rc::from(encode_face_attr(&FaceAttr {
        color_theme: p.color_theme.or(a.color_theme.filter(|_| p.paint.is_none())),
        paint: p.paint.or(a.paint.filter(|_| p.color_theme.is_none())),
        tex_index: p.tex_index.or(a.tex_index),
        opacity: p.opacity.or(a.opacity),
        reflectivity: p.reflectivity.or(a.reflectivity),
        self_illumination: p.self_illumination.or(a.self_illumination),
        shine: p.shine.or(a.shine),
        ..a
    })))
}

fn nothing_set() -> FaceAttr {
    FaceAttr { color_theme: None, tex_index: None, opacity: None, paint: None, reflectivity: None, self_illumination: None, shine: None, surface_effect: None }
}

/// The looks asked for, checked.
fn patch_of(p: &WindowPaint, name: &str, what: &str) -> Result<FaceAttr, SohError> {
    let mut out = nothing_set();
    if let Some(s) = p.slot {
        if s > 15 {
            return no(what, format!("{name}.slot must be a texture slot, 0 to 15"));
        }
        out.tex_index = Some(s);
    }
    if let Some(c) = p.color {
        if !c.iter().all(|x| (0.0..=1.0).contains(x)) {
            return no(what, format!("{name}.colour must be [red, green, blue], each 0 to 1"));
        }
        let [r, g, b] = c.map(|x| js_round(x * 65535.0) as u16);
        out.paint = Some(QColor { spec: 1, a: 65535, r, g, b, pad: 0 });
    }
    if let Some(t) = p.color_theme {
        if !(t.fract() == 0.0 && (0.0..=255.0).contains(&t)) {
            return no(what, format!("{name}.colourTheme must be a theme color's number"));
        }
        out.color_theme = Some(t as u8);
    }
    for (k, x, to) in [("selfIllumination", p.self_illumination, &mut out.self_illumination), ("shine", p.shine, &mut out.shine), ("reflectivity", p.reflectivity, &mut out.reflectivity)] {
        if x.is_some_and(|x| !(0.0..=1.0).contains(&x)) {
            return no(what, format!("{name}.{k} must be 0 to 1"));
        }
        *to = x.map(|x| x as f32);
    }
    Ok(out)
}

fn size(v: Option<f64>, name: &str, lo: f64, hi: f64, what: &str) -> Result<f64, SohError> {
    match v.filter(|v| *v >= lo && *v <= hi && v.is_finite()) {
        Some(v) => Ok(v),
        None => no(what, format!("{name} must be {} to {}{}", to_js_string(lo), to_js_string(hi), if hi == 1.0 { "" } else { " ft" })),
    }
}

// ------------------------------------------------------------------ the parts named

struct In {
    room: Option<Arc<Part>>,
    hulls: Vec<Arc<Part>>,
    through: Vec<Arc<Part>>,
}

fn part_named(d: &Design, id: PartId, ty: u8, type_name: &str, what: &str) -> Result<Arc<Part>, SohError> {
    let Some(p) = d.parts.held(id) else { return no(what, format!("there is no part {id}")) };
    match &p.body {
        PartBody::List { mesh, .. } if p.ty == ty => match mesh.faces() {
            0 => no(what, format!("part {id} has no faces")),
            _ => Ok(p.clone()),
        },
        _ => no(what, format!("part {id} is not a {type_name} (type {})", p.ty)),
    }
}

fn walls_of(d: &Design, w: &WindowIn, what: &str) -> Result<In, SohError> {
    let room = w.room.map(|id| part_named(d, id, ROOM, "Room", what)).transpose()?;
    let once: JsSet<PartId> = w.hull.iter().copied().collect();
    let hulls = once.iter().map(|id| part_named(d, *id, HULL, "Hull", what)).collect::<Result<Vec<_>, _>>()?;
    if room.is_none() && hulls.is_empty() {
        return no(what, "it needs a room, a hull or both");
    }
    let mut through: Vec<Arc<Part>> = vec![];
    for id in w.through.iter().flatten() {
        let id = part_id(*id, "through", what)?;
        if !through.iter().any(|p| p.id == id) {
            through.push(part_named(d, id, MESH, "Mesh", what)?);
        }
    }
    if !through.is_empty() && hulls.is_empty() {
        return no(what, "Mesh walls are cut between a hull and a room; name the hull too");
    }
    Ok(In { room, hulls, through })
}

fn part_id(x: f64, name: &str, what: &str) -> Result<PartId, SohError> {
    if !x.is_finite() || x.fract() != 0.0 {
        return no(what, format!("{name} must be a part id"));
    }
    if !(0.0..=65535.0).contains(&x) {
        return no(what, format!("there is no part {}", to_js_string(x)));
    }
    Ok(PartId(x as u16))
}

fn type_word(ty: u8) -> String {
    match ty {
        WINDOW => "window".into(),
        DOOR => "door".into(),
        MESH => "mesh".into(),
        ROOM => "room".into(),
        HULL => "hull".into(),
        _ => {
            let name = part_type_name(ty);
            let mut out = String::new();
            let mut low = false;
            for c in name.chars() {
                if low && c.is_ascii_uppercase() {
                    out.push(' ');
                }
                low = c.is_ascii_lowercase();
                out.push(c.to_ascii_lowercase());
            }
            out
        }
    }
}

fn name_of(p: &Part) -> String {
    format!("{} {}", type_word(p.ty), p.id)
}

fn group_of(p: &Part) -> Option<String> {
    p.header.group.as_ref().map(|g| String::from_utf16_lossy(g))
}

fn part_name(p: &Part) -> String {
    let group = group_of(p).filter(|g| !g.is_empty()).map_or(String::new(), |g| format!(" ({g})"));
    format!("{}{group}", name_of(p))
}

fn doors_and_windows(d: &Design) -> impl Iterator<Item = &Arc<Part>> {
    live(d).map(|x| x.1).filter(|p| p.ty == DOOR || p.ty == WINDOW)
}

fn in_the_way_there(p: &Part) -> String {
    format!("; {} is in the way there", part_name(p))
}

/// The face nearest a point, within reach, that the point is over.
fn nearest_face(b: &Body, center: &Vec3) -> Option<(f64, Vec3)> {
    let mut best: Option<(f64, Vec3)> = None;
    for t in b.faces.iter().flat_map(|x| &x.tris) {
        let [a, b, c] = t.pos();
        let n = tri_normal(&[a, b, c]);
        if !finite3(&n) {
            continue;
        }
        let h = dot(&sub(center, &a), &n);
        if h.abs() > REACH_FT || best.is_some_and(|x| h.abs() >= x.0 - 1e-9) {
            continue;
        }
        let q = sub(center, &scale(&n, h));
        let d = sub(&b, &a);
        let ex = scale(&d, 1.0 / js_max(1e-12, length(&d)));
        let ey = cross(&n, &ex);
        let flat = |p: &Vec3| -> Vec2 { [dot(&sub(p, &a), &ex), dot(&sub(p, &a), &ey)] };
        if holds(&[flat(&a), flat(&b), flat(&c)], &flat(&q), 1e-6) {
            best = Some((h.abs(), n));
        }
    }
    best
}

fn frame_at(center: &Vec3, n: &Vec3, up: Option<&Vec3>, what: &str) -> Result<Frame, SohError> {
    if up.is_some_and(|u| !finite3(u) || length(&cross(u, n)) < 1e-6) {
        return no(what, "up must be a vector that isn't along the window's direction");
    }
    let up0 = up.copied().unwrap_or(if n[2].abs() > 0.99 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] });
    let v = unit_recip(&sub(&up0, &scale(n, dot(&up0, n))));
    Ok(Frame { o: *center, n: *n, v, u: cross(&v, n), eye: None, far: 1.0, m: *n })
}

/// The triangle nearest along the window's direction at a point, past `start` when given.
fn seed_at(all: &[FTri], q: &Vec2, start: Option<f64>, reach: f64) -> Option<usize> {
    let (mut best, mut seed) = (reach, None);
    for (i, t) in all.iter().enumerate().filter(|x| holds(&x.1.q.uv, q, 1e-7)) {
        let d = t.q.depth(q);
        let k = start.map_or(d.abs(), |s| d - s);
        if !(k < -1e-4 || k >= best) {
            best = k;
            seed = Some(i);
        }
    }
    seed
}

/// The skin's mean normal over the openings.
fn mean_skin(f: &Frame, outer: &Body, shapes: &[Shape], mids: &[Vec2]) -> Option<Vec3> {
    let skin: Vec<FTri> = tris_of(f, &outer.faces).into_iter().filter(|t| t.q.facing > FACING).collect();
    let mut sum = [0.0; 3];
    for (s, mid) in shapes.iter().zip(mids) {
        let o = &s.opening;
        let b = box2(o);
        let over: Vec<FTri> = skin.iter().filter(|t| meets(&b, &t.q.uv) && shared_area(&t.q.uv, o) > 1e-12).cloned().collect();
        let seed = seed_at(&over, mid, None, REACH_FT)?;
        for t in joined(&over, &[seed]).0.into_iter().map(|i| &over[i]) {
            sum = add(&sum, &scale(&t.q.normal, shared_area(&t.q.uv, o) / t.q.facing));
        }
    }
    (length(&sum) > 1e-9).then(|| unit_recip(&sum))
}

fn mean_of(sheet: &[FTri]) -> Vec3 {
    let sum = sheet.iter().fold([0.0; 3], |x, t| add(&x, &cross(&sub(t.pos(1), t.pos(0)), &sub(t.pos(2), t.pos(0)))));
    scale(&sum, if dot(&sum, &sheet[0].q.normal) < 0.0 { -1.0 } else { 1.0 } / length(&sum))
}

fn degrees(a: &Vec3, b: &Vec3) -> f64 {
    (acos(js_max(-1.0, js_min(1.0, dot(a, b)))) * 180.0) / PI
}

/// An edge whose faces don't pair, and by how many.
type OpenEdge = (Vec3, Vec3, i32);

/// The first edge the cut left open that was closed, or closed by others along it.
fn new_gap(before: &[[Vec3; 3]], after: &[[Vec3; 3]]) -> Option<(Vec3, Vec3)> {
    const TOL: f64 = 1e-3;
    let mut one = Welds::new(before.iter().chain(after).flatten().copied());
    let mut open = |tris: &[[Vec3; 3]]| {
        let mut m: JsMap<(PosKey, PosKey), OpenEdge> = JsMap::new();
        for t in tris {
            let p = t.map(|v| one.one(&v));
            let k = p.map(|x| pos_key(&x));
            if k[0] == k[1] || k[1] == k[2] || k[2] == k[0] {
                continue;
            }
            for i in 0..3 {
                let j = (i + 1) % 3;
                let (lo, hi, way) = if k[i] < k[j] { (i, j, 1) } else { (j, i, -1) };
                m.get_or_set((k[lo], k[hi]), || (p[lo], p[hi], 0)).2 += way;
            }
        }
        m
    };
    let was = open(before);
    let count = |k| was.get(k).map_or(0, |e| e.2);
    let now = open(after);
    let fresh: Vec<&OpenEdge> = now.iter().filter(|(k, e)| e.2 != 0 && count(k) != e.2).map(|x| x.1).collect();
    let was: Vec<&OpenEdge> = was.values().filter(|e| e.2 != 0).collect();
    let span = |e: &OpenEdge, o: &OpenEdge| -> Option<(f64, f64)> {
        let d = sub(&e.1, &e.0);
        let l = length(&d);
        let at = |p: &Vec3| {
            let q = sub(p, &e.0);
            let k = dot(&q, &d) / l;
            (k, length(&sub(&q, &scale(&d, k / l))))
        };
        let (a, b) = (at(&o.0), at(&o.1));
        if a.1 > TOL || b.1 > TOL {
            return None;
        }
        let (lo, hi) = (js_max(0.0, js_min(a.0, b.0)), js_min(l, js_max(a.0, b.0)));
        (hi > lo).then_some((lo, hi))
    };
    let gap = fresh.iter().enumerate().find(|(i, e)| {
        let d = sub(&e.1, &e.0);
        let others = fresh.iter().enumerate().filter(|(j, o)| j != i && (dot(&sub(&o.1, &o.0), &d) > 0.0) != ((o.2 > 0) == (e.2 > 0)));
        let mut spans: Vec<(f64, f64)> = was.iter().filter_map(|o| span(e, o)).chain(others.filter_map(|(_, o)| span(e, o))).collect();
        sort_by_first(&mut spans);
        let mut reach = 0.0;
        for (lo, hi) in spans {
            if lo > reach + TOL {
                break;
            }
            reach = js_max(reach, hi);
        }
        reach < length(&d) - TOL
    });
    gap.map(|(_, e)| (e.0, e.1))
}

/// A triangle that can't be seen through.
struct Solid {
    a: Vec3,
    e: Vec3,
    g: Vec3,
    n: Vec3,
    part: Arc<Part>,
}

fn solid(p: &Arc<Part>, [a, b, c]: [Vec3; 3]) -> Option<Solid> {
    let n = tri_normal(&[a, b, c]);
    finite3(&n).then(|| Solid { a, e: sub(&b, &a), g: sub(&c, &a), n, part: p.clone() })
}

fn solids_in(d: &Design) -> Result<Vec<Solid>, SohError> {
    let mut out = vec![];
    for (_, p) in live(d).filter(|(_, p)| is_seen(p)) {
        let Some(m) = mesh_of(p) else { continue };
        for f in 0..m.faces() {
            if decode_face_attr(m.attr(f))?.opacity.map_or(1.0, f64::from) >= SOLID_OPACITY {
                out.extend(each_tri((m, f)).filter_map(|t| solid(p, t)));
            }
        }
    }
    Ok(out)
}

#[derive(Clone, Copy, PartialEq)]
enum Facing {
    Front,
    Back,
    Either,
}

/// The first solid a line meets past `from`, on the side asked for.
fn first_met<'s>(solids: impl Iterator<Item = &'s Solid>, o: &Vec3, dir: &Vec3, from: f64, side: Facing) -> Option<(f64, &'s Arc<Part>)> {
    let mut best: Option<(f64, &Arc<Part>)> = None;
    for t in solids {
        let toward = dot(&t.n, dir);
        let wrong = match side {
            Facing::Front => toward >= -1e-9,
            Facing::Back => toward <= 1e-9,
            Facing::Either => toward.abs() < 1e-9,
        };
        if wrong {
            continue;
        }
        let k = dot(&sub(&t.a, o), &t.n) / toward;
        if !(k > from) || best.is_some_and(|b| k >= b.0) {
            continue;
        }
        let q = [0, 1, 2].map(|i| o[i] + dir[i] * k - t.a[i]);
        let c = cross(&t.e, &t.g);
        let dd = dot(&c, &c);
        let (x, y) = (dot(&cross(&q, &t.g), &c) / dd, dot(&cross(&t.e, &q), &c) / dd);
        if x >= -1e-9 && y >= -1e-9 && x + y <= 1.0 + 1e-9 {
            best = Some((k, &t.part));
        }
    }
    best
}

// ------------------------------------------------------------------ making a window

impl AddWindow {
    fn count(&self) -> f64 {
        self.opts.as_ref().ok().and_then(|o| o.row.as_ref()).map_or(1.0, |r| r.count)
    }
}

/// Adds a window to a design, trying a hair larger or smaller where the cut comes out unclean.
fn make_window(d: &Arc<Design>, where_: &WindowIn, at: &WindowAt, opts: &AddWindowOptions, what: &str) -> Result<InTurnResult, SohError> {
    let mut first: Option<SohError> = None;
    for by in TRIES {
        match make_sized(d, where_, at, opts, what, by) {
            Ok(r) => return Ok(r),
            Err(e) => {
                let (bad_cut, e) = e.split();
                if first.is_none() && !bad_cut && !(e.kind == "SohError" && e.message.contains("can't be fitted")) {
                    return Err(e);
                }
                first.get_or_insert(e);
            }
        }
    }
    Err(first.unwrap_or_else(|| SohError::new(what)))
}

/// A window as asked for, checked, with what is worked out before its direction is known.
struct Job<'a> {
    d: &'a Arc<Design>,
    what: &'a str,
    up: Option<Vec3>,
    walls: In,
    inner: Option<Rc<Body>>,
    outer: Option<Rc<Body>>,
    shapes: Vec<Shape>,
    mids: Vec<Vec2>,
    glass: FaceAttr,
    opacity: f64,
    inset: f64,
    smooth: bool,
    jamb: FaceAttr,
    splay: f64,
    /// A frame's looks, width and depth.
    frame: Option<(FaceAttr, f64, f64)>,
    side: AddWindowOptionsFrameSide,
    bars: FaceAttr,
    has_bars: bool,
    bar_depth: f64,
    panes: AddWindowOptionsPanes,
    allow_blind: bool,
    group: Option<String>,
}

fn mid_of(opening: &[Vec2], want: Vec2, what: &str) -> Result<Vec2, SohError> {
    if inside(opening, &want) {
        return Ok(want);
    }
    Ok(convex_pieces(opening, what)?.first().map_or(want, third))
}

fn apart(list: &[Shape], how: &str, what: &str) -> Result<(), SohError> {
    let edge = |s: &Shape| s.rim.clone().unwrap_or_else(|| s.opening.clone());
    for (i, a) in list.iter().enumerate() {
        let grown = grow(&edge(a), STRIP_FT);
        for (j, b) in list.iter().enumerate().skip(i + 1) {
            if overlap(&grown, &edge(b)) {
                return no(what, format!("windows {} and {} of the row overlap{how}; space them further apart", i + 1, j + 1));
            }
        }
    }
    Ok(())
}

/// The outline asked for, counterclockwise.
fn outline_of(at: &WindowAt, by: f64, what: &str) -> Result<Vec<Vec2>, SohError> {
    let mut base = match &at.polygon {
        Some(p) => {
            if at.width.is_some() || at.height.is_some() || at.radius.is_some() {
                return no(what, "give a polygon or a width and height, not both");
            }
            if p.len() < 3 || p.len() > MAX_OUTLINE || !p.iter().flatten().all(|x| x.is_finite()) {
                return no(what, format!("polygon must be 3 to {MAX_OUTLINE} corners [across, up]"));
            }
            let mut base = p.clone();
            if area_of(&base) < 0.0 {
                base.reverse();
            }
            let least = to_js_string(2.0 * CUT_SNAP_FT);
            for (i, (a, b)) in sides(&base).enumerate() {
                let gap = apart2(a, b);
                if gap < 2.0 * CUT_SNAP_FT {
                    return no(what, format!("corners {} and {} of the polygon are {} ft apart; they must be at least {least} ft apart", i + 1, (i + 1) % base.len() + 1, to_fixed(gap, 3)));
                }
            }
            if self_crosses(&base) || !(area_of(&base) > 1e-3) {
                return no(what, "the polygon crosses itself or has no area");
            }
            base
        }
        None => {
            let w = size(at.width, "width", 0.1, 1000.0, what)?;
            let h = size(at.height, "height", 0.1, 1000.0, what)?;
            let r = if at.radius.is_none() { 0.0 } else { size(at.radius, "radius", 0.0, js_min(w, h) / 2.0, what)? };
            rounded_rect(w, h, if r > 0.0 && r < 4.0 * SNAP_FT { 0.0 } else { r })
        }
    };
    if by != 1.0 {
        let b = box2(&base);
        let mid = [(b[0] + b[1]) / 2.0, (b[2] + b[3]) / 2.0];
        base.iter_mut().for_each(|p| *p = lerp2(&mid, p, by));
    }
    Ok(base)
}

fn make_sized(d: &Arc<Design>, where_: &WindowIn, at: &WindowAt, opts: &AddWindowOptions, what: &str, by: f64) -> Result<InTurnResult, Halt> {
    let walls = walls_of(d, where_, what)?;
    if !finite3(&at.center) {
        return Ok(no(what, "center must be a point [x, y, z] of finite numbers")?);
    }
    let base = outline_of(at, by, what)?;
    let paint = |x: Option<WindowPaint>, name: &str| x.map_or(Ok(nothing_set()), |p| patch_of(&p, name, what));
    let g = opts.glass.clone().unwrap_or_default();
    let mut glass = paint(opts.glass.as_ref().map(|g| g.paint()), "glass")?;
    let plain = glass.paint.is_none() && glass.color_theme.is_none() && glass.tex_index.is_none() && g.plating != Some(true);
    if plain {
        glass.paint = patch_of(&WindowPaint { color: Some(GLASS_COLOR), ..WindowPaint::default() }, "glass", what)?.paint;
    }
    let alone = walls.hulls.is_empty() || (walls.room.is_none() && walls.through.is_empty());
    let opacity = if g.opacity.is_none() { if alone { SINGLE_PANE_OPACITY } else { WINDOW_OPACITY } } else { size(g.opacity, "glass.opacity", 0.0, 1.0, what)? };
    let inset = if g.inset.is_none() { 0.0 } else { size(g.inset, "glass.inset", 0.0, 100.0, what)? };
    let jamb = paint(opts.jamb.as_ref().map(|j| j.paint()), "jamb")?;
    let (splay, eye) = opts.jamb.as_ref().map_or((0.0, None), |j| (j.splay.unwrap_or(0.0), j.eye));
    if !(splay.abs() <= MAX_SPLAY) {
        return Ok(no(what, format!("jamb.splay must be -{MAX_SPLAY} to {MAX_SPLAY} degrees"))?);
    }
    if eye.is_some_and(|e| !finite3(&e)) {
        return Ok(no(what, "jamb.eye must be a point [x, y, z] of finite numbers")?);
    }
    if alone && (splay != 0.0 || eye.is_some()) {
        return Ok(no(what, "there is only one wall here, so no jamb to splay; name the room and the hull")?);
    }
    let frame = match &opts.frame {
        None => None,
        Some(x) => {
            let looks = patch_of(&x.paint(), "frame", what)?;
            let width = size(Some(x.width), "frame.width", 0.02, 20.0, what)?;
            Some((looks, width, if x.depth.is_none() { 0.15 } else { size(x.depth, "frame.depth", 0.02, 5.0, what)? }))
        }
    };
    let m = opts.mullions.clone().unwrap_or_default();
    let bars = paint(opts.mullions.as_ref().map(|m| m.paint()), "mullions")?;
    let counts = [m.vertical.unwrap_or(0.0), m.horizontal.unwrap_or(0.0)];
    if !counts.iter().all(|c| c.fract() == 0.0 && (0.0..=MAX_MULLIONS).contains(c)) {
        return Ok(no(what, format!("mullions.vertical and horizontal must be whole numbers from 0 to {MAX_MULLIONS}"))?);
    }
    let bar_w = if m.width.is_none() { 0.2 } else { size(m.width, "mullions.width", 0.02, 20.0, what)? };
    let bar_depth = if m.depth.is_none() { 0.3 } else { size(m.depth, "mullions.depth", 0.04, 20.0, what)? };
    let mut shifts: Vec<Vec2> = vec![[0.0, 0.0]];
    if let Some(row) = &opts.row {
        if !(row.count.fract() == 0.0 && (1.0..=MAX_WINDOWS).contains(&row.count)) {
            return Ok(no(what, format!("row.count must be a whole number from 1 to {MAX_WINDOWS}"))?);
        }
        let step = size(Some(row.spacing), "row.spacing", 0.01, 1000.0, what)?;
        let place = |i: u32| (f64::from(i) - (row.count - 1.0) / 2.0) * step;
        shifts = (0..row.count as u32).map(|i| if row.along == Some(AddWindowOptionsRowAlong::Up) { [0.0, place(i)] } else { [place(i), 0.0] }).collect();
    }
    let b = box2(&base);
    let (lo, hi) = ([b[0], b[2]], [b[1], b[3]]);
    for (axis, c) in counts.iter().enumerate() {
        let strip = (hi[axis] - lo[axis] - c * bar_w) / (c + 1.0);
        if strip <= 0.0 {
            return Ok(no(what, format!("{c} mullions {} ft wide leave no glass between them", f2(bar_w)))?);
        }
        if *c > 0.0 && strip <= 2.0 * CUT_SNAP_FT {
            let (bars, leave) = if *c == 1.0 { ("mullion", "leaves") } else { ("mullions", "leave") };
            return Ok(no(what, format!("{c} {bars} {} ft wide {leave} glass strips {} ft wide; each must be wider than {} ft", f2(bar_w), to_fixed(strip, 3), to_js_string(2.0 * CUT_SNAP_FT)))?);
        }
    }
    let rim = frame.as_ref().map(|x| grow(&base, x.1));
    if rim.as_ref().is_some_and(|r| self_crosses(r) || area_of(r) <= area_of(&base)) {
        return Ok(no(what, "the frame is too wide for the outline's notches")?);
    }
    let moved = |p: &[Vec2], s: &Vec2| -> Vec<Vec2> { p.iter().map(|q| [q[0] + s[0], q[1] + s[1]]).collect() };
    let shapes: Vec<Shape> = shifts
        .iter()
        .map(|s| {
            let bar = |axis: usize, i: u32| {
                let m = lo[axis] + (f64::from(i + 1) * (hi[axis] - lo[axis])) / (counts[axis] + 1.0) + s[axis];
                Bar { axis, from: m - bar_w / 2.0, to: m + bar_w / 2.0 }
            };
            let bars = [0, 1].into_iter().flat_map(|axis| (0..counts[axis] as u32).map(move |i| (axis, i))).map(|(axis, i)| bar(axis, i)).collect();
            Shape { opening: moved(&base, s), rim: rim.as_ref().map(|r| moved(r, s)), bars }
        })
        .collect();
    apart(&shapes, if frame.is_some() { " (with their frames)" } else { "" }, what)?;
    let mids = shapes.iter().zip(&shifts).map(|(s, at)| mid_of(&s.opening, *at, what)).collect::<Result<Vec<_>, _>>()?;
    let first_wall = walls.room.as_ref().or(walls.through.first());
    let inner = first_wall.map(|p| Rc::new(body_of(vec![p.clone()], name_of(p))));
    let outer = walls.hulls.first().map(|h| {
        let ids: Vec<String> = walls.hulls.iter().map(|h| h.id.to_string()).collect();
        Rc::new(body_of(walls.hulls.clone(), if ids.len() > 1 { format!("hulls {}", ids.join(" and ")) } else { name_of(h) }))
    });
    let job = Job {
        d,
        what,
        up: at.up,
        inner,
        outer,
        shapes,
        mids,
        glass,
        opacity,
        inset,
        smooth: g.smooth != Some(false),
        jamb,
        splay,
        side: opts.frame.as_ref().and_then(|x| x.side).unwrap_or(AddWindowOptionsFrameSide::Outside),
        frame,
        bars,
        has_bars: counts[0] + counts[1] > 0.0,
        bar_depth,
        panes: opts.panes.unwrap_or(AddWindowOptionsPanes::Each),
        allow_blind: opts.blind == Some(AddWindowOptionsBlind::Allow),
        group: opts.group.clone(),
        walls,
    };
    job.aim(at, eye)
}

/// The outlines of holes to cut through walls the sheet isn't on.
struct Hole {
    lines: Lines,
    shapes: Vec<Shape>,
    columns: Columns2,
}

impl Job<'_> {
    fn no<T>(&self, text: impl std::fmt::Display) -> Result<T, Halt> {
        Ok(no(self.what, text)?)
    }

    /// A door or window at a point, for a refusal.
    fn near(&self, center: &Vec3) -> String {
        let at = |p: &&Arc<Part>| {
            let b = box_of(shown_meshes(p).into_iter().flat_map(|m| m.shape.pos.view().iter()));
            b.is_some_and(|b| (0..3).all(|k| b.min[k] - 0.5 <= center[k] && b.max[k] + 0.5 >= center[k]))
        };
        doors_and_windows(self.d).find(at).map_or(String::new(), |p| in_the_way_there(p))
    }

    /// Which way the opening runs, then the cut.
    fn aim(&self, at: &WindowAt, eye: Option<Vec3>) -> Result<InTurnResult, Halt> {
        let center = at.center;
        let given = match &at.direction {
            Some(WindowAtDirection::Point(v)) => Some(*v),
            _ => None,
        };
        if given.is_some_and(|v| !finite3(&v) || !(length(&v) > 1e-9)) {
            return self.no("direction must be 'skin', 'straight' or a vector [x, y, z] out of the ship");
        }
        let wall_there = self.walls.room.as_ref().and(self.inner.as_ref()).and_then(|b| nearest_face(b, &center));
        let skin_there = self.outer.as_ref().and_then(|b| nearest_face(b, &center));
        let on_skin = skin_there.filter(|s| self.inner.is_none() || wall_there.is_none_or(|w| s.0 < 0.3 && s.0 < w.0));
        let reach = if on_skin.is_some() && self.inner.is_some() { 3.0 * REACH_FT } else { REACH_FT };
        if let Some(eye) = eye {
            if at.direction.is_some() {
                return self.no("jamb.eye says which way the jamb runs, so it takes no direction");
            }
            if self.inset > 0.0 {
                return self.no("glass can't be set into a jamb that runs along the lines of sight (glass.inset)");
            }
            let way = sub(&center, &eye);
            if !(length(&way) > 2.0 * NEAR_EYE) {
                return self.no("jamb.eye is at the window itself");
            }
            return self.cut_along(&center, reach, None, &unit_recip(&way), Some(eye));
        }
        if let Some(v) = given {
            return self.cut_along(&center, reach, None, &unit_recip(&v), None);
        }
        let straight = wall_there.map(|w| scale(&w.1, -1.0));
        let out = on_skin.map(|s| s.1);
        let straight_out = matches!(at.direction, Some(WindowAtDirection::Straight));
        let Some(mut n) = (if straight_out { straight.or(out) } else { out.or(straight) }) else {
            let name = match (&self.walls.room, &self.outer) {
                (Some(r), _) => name_of(r),
                (None, Some(b)) => b.name.clone(),
                (None, None) => String::new(),
            };
            return self.no(format!("{name} has no face within {REACH_FT} ft of {}{}", at3(&center), self.near(&center)));
        };
        if straight_out {
            return self.cut_along(&center, reach, None, &n, None);
        }
        let (mut at_, mut reach, mut asked) = (center, reach, None);
        if let Some(outer) = &self.outer {
            let from = n;
            let f0 = frame_at(&center, &n, self.up.as_ref(), self.what)?;
            let mut pivot = center;
            if on_skin.is_none() {
                let ahead: Vec<FTri> = tris_of(&f0, &outer.faces).into_iter().filter(|t| t.q.facing > FACING && dot(&t.q.normal, &n) > 0.0).collect();
                if let Some(i) = seed_at(&ahead, &[0.0, 0.0], Some(0.0), f64::INFINITY) {
                    pivot = add(&center, &scale(&n, ahead[i].q.depth(&[0.0, 0.0])));
                }
            }
            for _ in 0..8 {
                let Some(m) = mean_skin(&frame_at(&pivot, &n, self.up.as_ref(), self.what)?, outer, &self.shapes, &self.mids) else { break };
                let turned = degrees(&m, &n);
                n = m;
                if turned < 0.02 {
                    break;
                }
            }
            if degrees(&n, &from) < 0.2 {
                n = from;
            } else if self.inner.is_some() {
                if on_skin.is_none() {
                    asked = Some(center);
                }
                at_ = pivot;
                reach = 3.0 * REACH_FT;
            }
        }
        let tilt = straight.map_or(0.0, |s| degrees(&n, &s));
        let made = self.cut_along(&at_, reach, asked, &n, None);
        if !(tilt > 2.0) {
            return made;
        }
        made.map_err(|e| {
            let (bad_cut, e) = e.split();
            if e.kind != "SohError" {
                return Halt::Refused(e);
            }
            let e = SohError::new(format!("{} (the opening is square to the skin, {}° off the room's wall; direction: 'straight' goes straight out of the wall)", e.message, to_fixed(tilt, 0)));
            if bad_cut { Halt::BadCut(e) } else { Halt::Refused(e) }
        })
    }

    /// A door or window in the opening, for a refusal.
    fn there(&self, f: &Frame) -> String {
        let in_it = |t: &Seen| {
            let near = js_min(js_min((t.s[0] - f.plane()).abs(), (t.s[1] - f.plane()).abs()), (t.s[2] - f.plane()).abs());
            !(near > REACH_FT) && self.shapes.iter().any(|s| meets(&box2(&s.opening), &t.uv) && (shared_area(&t.uv, &s.opening) > 1e-6 || t.uv.iter().any(|q| inside(&s.opening, q))))
        };
        let there = |p: &&Arc<Part>| shown_meshes(p).into_iter().flat_map(|m| mesh_tris(m)).filter_map(|t| seen(f, &t)).any(|t| in_it(&t));
        doors_and_windows(self.d).find(there).map_or(String::new(), |p| in_the_way_there(p))
    }

    fn hole(&self, list: &[Shape]) -> Result<Hole, SohError> {
        Ok(Hole { lines: lines_of(list, false, false), shapes: bare_of(list, false, false), columns: Columns2::new(list.iter().map(|s| &s.opening), self.what)? })
    }

    /// The inner wall's openings where the jamb is splayed or runs to an eye, with that wall and the skin, and how deep the straight lip is.
    fn splayed(&self, f: &mut Frame, inner: &Rc<Body>, outer: &Rc<Body>, reach: f64) -> Result<(Wall, Wall, Vec<Shape>, f64), Halt> {
        let what = self.what;
        let walls: Vec<FTri> = tris_of(f, &inner.faces).into_iter().filter(|t| t.q.facing < -FACING).collect();
        let first = f.eye.map(|_| NEAR_EYE);
        let mut seeds = vec![];
        for m in &self.mids {
            match seed_at(&walls, m, first, if f.eye.is_some() { f64::INFINITY } else { reach }) {
                Some(s) => seeds.push(s),
                None => return self.no(format!("{} has no face facing in at {} {}{}", inner.name, at3(&f.point(m, f.plane())), where_from(f, reach), self.there(f))),
            }
        }
        let outside = self.side != AddWindowOptionsFrameSide::Inside;
        let start = |w: usize| Some(walls[seeds[w]].q.depth(&self.mids[w]));
        let skin = wall_sheet(f, outer, 1.0, &self.shapes, outside, &self.mids, &start, reach, what, &|| self.there(f))?;
        f.m = mean_of(&skin.sheet);
        let f = &*f;
        let all: Vec<Vec2> = self.shapes.iter().flat_map(|s| s.opening.iter().copied()).collect();
        let wide = box2(&all);
        let wide = [wide[0] - 20.0, wide[1] + 20.0, wide[2] - 20.0, wide[3] + 20.0];
        let mut near: Vec<FTri> = vec![];
        let mut place = vec![usize::MAX; walls.len()];
        for (i, t) in walls.iter().enumerate().filter(|(i, t)| seeds.contains(i) || meets(&wide, &t.q.uv)) {
            place[i] = near.len();
            near.push(t.clone());
        }
        let seeds: Vec<usize> = seeds.iter().map(|i| place[*i]).collect();
        let wall: Vec<FTri> = joined(&near, &seeds).0.into_iter().map(|i| near[i].clone()).collect();
        let mut least = f64::INFINITY;
        let mut inner_shapes = vec![];
        for s in &self.shapes {
            let spots = sides(&s.opening).flat_map(|(a, b)| [0.0, 0.25, 0.5, 0.75].map(|k| lerp2(a, b, k)));
            let gaps: Vec<(f64, f64)> = spots
                .map(|q| {
                    let at = depth_at(&wall, &q);
                    (depth_at(&skin.sheet, &q) - at, if f.eye.is_some() { f.far / at } else { 1.0 })
                })
                .collect();
            least = gaps.iter().fold(least, |l, g| js_min(l, g.0));
            if self.splay == 0.0 {
                inner_shapes.push(s.clone());
                continue;
            }
            let start = js_min(LIP_FT, js_max(0.0, least * 0.3));
            let sum = gaps.iter().fold(0.0, |x, (g, k)| x + js_max(0.0, g - start) * k);
            let opening = grow(&s.opening, (tan((self.splay * PI) / 180.0) * sum) / gaps.len() as f64);
            if self_crosses(&opening) || !(area_of(&opening) > 1e-3) || (area_of(&opening) > area_of(&s.opening)) != (self.splay > 0.0) {
                return self.no("a jamb splayed like that would cross itself; splay it less, or make the opening bigger");
            }
            let rim = self.frame.as_ref().map(|x| grow(&opening, x.1));
            if rim.as_ref().is_some_and(|r| self_crosses(r) || area_of(r) <= area_of(&opening)) {
                return self.no("the frame is too wide for the outline's notches");
            }
            inner_shapes.push(Shape { opening, rim, bars: s.bars.clone() });
        }
        let lip = js_max(js_min(LIP_FT, js_max(0.0, least) * 0.3), if self.inset > 0.0 { self.inset + 0.02 } else { 0.0 });
        if !(lip < least - 1e-3) && least > MIN_JAMB_FT {
            return self.no(format!("glass set in {} ft leaves no room to splay the jamb, which is {} ft deep at its thinnest", f2(self.inset), f2(least)));
        }
        apart(&inner_shapes, " inside, where their jambs splay", what)?;
        let mids = inner_shapes.iter().zip(&self.mids).map(|(s, m)| mid_of(&s.opening, *m, what)).collect::<Result<Vec<_>, _>>()?;
        let inside_rim = self.side != AddWindowOptionsFrameSide::Outside;
        let inner = wall_sheet(f, inner, -1.0, &inner_shapes, inside_rim, &mids, &|_| first, reach, what, &|| self.there(f))?;
        Ok((inner, skin, inner_shapes, lip))
    }

    /// A body cut: its sheet along the sheet's lines, and whatever else of it is between the wall and the skin in the opening, `off` further than them.
    fn cut_body(&self, f: &Frame, b: &Body, sheet: &[FTri], lines: &Lines, shapes: &[Shape], hole: &Hole, off: f64, depths: &Depths<'_>) -> Result<Cut, SohError> {
        let what = self.what;
        let all = tris_of(f, &b.faces);
        let on: HashSet<(u32, u32)> = sheet.iter().map(FTri::id).collect();
        let (mut cut, mut gone): (HashSet<[PosKey; 3]>, HashSet<[PosKey; 3]>) = Default::default();
        let key = |t: &Tri3| t.pos().map(|p| pos_key(&p));
        for t in all.iter().filter(|t| !on.contains(&t.id()) && hole.columns.boxes.iter().any(|x| meets(x, &t.q.uv))) {
            let q: Vec<Vec3> = hole.columns.pieces.iter().flatten().flat_map(|piece| clip_to_column(&t.q, piece, 1e-4)).collect();
            let between = |x: &&Vec3| {
                let at = [x[0], x[1]];
                let least = if depths.inner.is_some() { depths.at_in(&at) } else { depths.at_out(&at) - CLEAR_FT } - off;
                let most = if depths.outer.is_some() { depths.at_out(&at) } else { depths.at_in(&at) + CLEAR_FT } + off;
                x[2] >= least - 1e-4 && x[2] <= most + 1e-4
            };
            let n = q.iter().filter(between).count();
            if n == 0 {
                continue;
            }
            let part = &b.parts[b.owner[t.face as usize] as usize];
            let at = at3(t.pos(0));
            if n < q.len() {
                let wall = if self.walls.room.as_ref().is_some_and(|r| Arc::ptr_eq(r, part)) { "room" } else { "wall" };
                return no(what, format!("{} has a face that comes through the {wall} in the opening, at {at}; trim it first", part_name(part)));
            }
            if t.q.uv.iter().all(|x| hole.shapes.iter().any(|s| inside(&s.opening, x))) {
                gone.insert(key(&t.t));
            } else if t.q.facing.abs() > FACING {
                cut.insert(key(&t.t));
            } else {
                return no(what, format!("{} has a face edge-on across the opening, at {at}; trim it first", part_name(part)));
            }
        }
        let here = format!("{what}: in {}", b.name);
        let first = match sheet.is_empty() {
            true => Cut { faces: b.faces.clone(), owner: b.owner.clone(), pieces: vec![] },
            false => cut_faces(f, &b.faces, &b.owner, &widened(all, sheet, &b.faces, &b.owner), lines, shapes, &here)?,
        };
        if cut.is_empty() && gone.is_empty() {
            return Ok(first);
        }
        let mut out = Cut { faces: vec![], owner: vec![], pieces: first.pieces };
        for (face, owner) in first.faces.into_iter().zip(first.owner) {
            if face.tris.iter().any(|t| gone.contains(&key(t))) {
                out.faces.extend(face.tris.iter().filter(|t| !gone.contains(&key(t))).map(|t| one_tri(face.attr.clone(), t.clone(), face.of)));
            } else {
                out.faces.push(face);
            }
            out.owner.resize(out.faces.len(), owner);
        }
        let mut left: Vec<FTri> = tris_of(f, &out.faces).into_iter().filter(|t| cut.contains(&key(&t.t))).collect();
        while !left.is_empty() {
            let layer: HashSet<usize> = joined(&left, &[0]).0.into_iter().collect();
            let keys: HashSet<[PosKey; 3]> = layer.iter().map(|i| key(&left[*i].t)).collect();
            let sheet: Vec<FTri> = tris_of(f, &out.faces).into_iter().filter(|t| keys.contains(&key(&t.t))).collect();
            let next = cut_faces(f, &out.faces, &out.owner, &sheet, &hole.lines, &hole.shapes, &here)?;
            (out.faces, out.owner) = (next.faces, next.owner);
            left = left.into_iter().enumerate().filter(|(i, _)| !layer.contains(i)).map(|x| x.1).collect();
        }
        Ok(out)
    }

    fn cut_along(&self, center: &Vec3, reach: f64, asked: Option<Vec3>, out: &Vec3, eye: Option<Vec3>) -> Result<InTurnResult, Halt> {
        let what = self.what;
        let shapes = &self.shapes;
        let mut f = frame_at(center, out, self.up.as_ref(), what)?;
        if let Some(eye) = eye {
            f.eye = Some(eye);
            f.far = length(&sub(center, &eye));
        }
        let outside = self.side != AddWindowOptionsFrameSide::Inside;
        let inside_rim = self.side != AddWindowOptionsFrameSide::Outside;
        let (mut inner, mut outer, mut splayed, mut lip) = (None, None, None, 0.0);
        match (&self.inner, &self.outer) {
            (Some(i), Some(o)) if self.splay != 0.0 || f.eye.is_some() => {
                let (a, b, list, deep) = self.splayed(&mut f, i, o, reach)?;
                (inner, outer, lip) = (Some(a), Some(b), deep);
                splayed = (self.splay != 0.0).then_some(list);
            }
            (i, o) => {
                let there = || self.there(&f);
                if let Some(i) = i {
                    inner = Some(wall_sheet(&f, i, -1.0, shapes, inside_rim || self.walls.hulls.is_empty(), &self.mids, &|_| None, reach, what, &there)?);
                }
                if let Some(o) = o {
                    let from = |w: usize| inner.as_ref().map(|i| depth_at(&i.sheet, &self.mids[w]));
                    outer = Some(wall_sheet(&f, o, 1.0, shapes, outside, &self.mids, &from, reach, what, &there)?);
                }
            }
        }
        let f = &f;
        let inner_shapes = splayed.as_ref().unwrap_or(shapes);
        let (Some(glass_wall), Some(near_wall)) = (outer.as_ref().or(inner.as_ref()), inner.as_ref().or(outer.as_ref())) else { return self.no("it needs a room, a hull or both") };
        let depths = Depths { inner: inner.as_ref(), outer: outer.as_ref(), near: near_wall, far: glass_wall };
        let (depth_in, depth_out) = (|q: &Vec2| depths.at_in(q), |q: &Vec2| depths.at_out(q));
        if let (Some(i), Some(o)) = (&inner, &outer) {
            self.check_gap(f, i, o, inner_shapes)?;
        } else if self.inset > 0.0 {
            return self.no("glass is set into the thickness between a wall and a skin, and there is only one here");
        }
        if let (Some(i), Some(asked)) = (&inner, &asked) {
            let b = box2(&inner_shapes.iter().flat_map(|s| s.opening.iter().copied()).collect::<Vec<_>>());
            let q = f.uv(asked);
            if q[0] < b[0] || q[0] > b[1] || q[1] < b[2] || q[1] > b[3] {
                let far = length(&sub(&f.point(&[(b[0] + b[1]) / 2.0, (b[2] + b[3]) / 2.0], depth_at(&i.sheet, &self.mids[0])), asked));
                return self.no(format!("square to the skin, the opening would come through {}'s wall {} ft from {}, where it was asked for; bring the wall nearer the skin, or run the jamb along the lines of sight (jamb.eye, or addWindscreen)", i.body.name, f2(far), at3(asked)));
            }
        }
        let cut_ids: HashSet<PartId> = self.walls.room.iter().chain(&self.walls.hulls).chain(&self.walls.through).map(|p| p.id).collect();
        let clear = js_max(CLEAR_FT, self.frame.as_ref().map_or(0.0, |x| x.2));
        let edge = |list: &[Shape]| Columns2::new(list.iter().map(|s| s.rim.as_ref().unwrap_or(&s.opening)), what);
        let mut way = in_the_way(self.d, f, &edge(shapes)?, &depth_in, &depth_out, if splayed.is_some() { 0.0 } else { clear }, clear, &cut_ids);
        if way.is_none() && splayed.is_some() {
            way = in_the_way(self.d, f, &edge(inner_shapes)?, &depth_in, &depth_out, clear, -lip, &cut_ids);
        }
        if let Some((p, at)) = way {
            let hint = if p.ty == MESH && !self.walls.hulls.is_empty() { "; move it, or name it in through to cut it too" } else { "" };
            return self.no(format!("{} is in the way at {}{hint}", part_name(&p), at3(&at)));
        }
        let small = self.hole(shapes)?;
        let wide = match &splayed {
            Some(l) if area_of(&l[0].opening) > area_of(&shapes[0].opening) => Some(self.hole(l)?),
            _ => None,
        };
        let wide = wide.as_ref().unwrap_or(&small);
        let mut cuts: Vec<(Rc<Body>, Cut)> = vec![];
        for (wall, is_outer) in inner.iter().map(|w| (w, false)).chain(outer.iter().map(|w| (w, true))) {
            let list = if is_outer { shapes } else { inner_shapes };
            let rim_here = self.frame.is_some() && if is_outer { outside } else { outer.is_none() || inside_rim };
            let glass_here = is_outer || outer.is_none();
            let cut = self.cut_body(f, &wall.body, &wall.sheet, &lines_of(list, rim_here, glass_here), &bare_of(list, rim_here, glass_here), if is_outer { &small } else { wide }, 0.0, &depths)?;
            cuts.push((wall.body.clone(), cut));
        }
        for p in self.walls.through.iter().filter(|p| !self.inner.as_ref().is_some_and(|b| Arc::ptr_eq(&b.parts[0], p))) {
            let b = Rc::new(body_of(vec![p.clone()], name_of(p)));
            let cut = self.cut_body(f, &b, &[], &wide.lines, &wide.shapes, wide, 0.0, &depths)?;
            cuts.push((b, cut));
        }
        self.cut_decals(f, &cut_ids, &small, inner_shapes, clear, &depths, &mut cuts)?;
        self.glaze(f, &cuts, glass_wall, &depths, inner_shapes, splayed.is_some(), lip, &cut_ids)
    }

    /// Refuses walls that cross, or are too near each other for a jamb, in the opening.
    fn check_gap(&self, f: &Frame, inner: &Wall, outer: &Wall, inner_shapes: &[Shape]) -> Result<(), Halt> {
        let (a, b) = (&inner.body.name, &outer.body.name);
        for (s, i) in self.shapes.iter().zip(inner_shapes) {
            let others = i.opening.iter().chain(inner.sheet.iter().chain(&outer.sheet).flat_map(|t| &t.q.uv)).filter(|q| inside(&s.opening, q));
            for q in s.opening.iter().chain(others) {
                let deep = depth_at(&inner.sheet, q);
                let gap = depth_at(&outer.sheet, q) - deep;
                let p = at3(&f.point(q, deep));
                if gap < -1e-4 {
                    return self.no(format!("{a}'s wall is {} ft outside {b}'s skin at {p}", f2(-gap)));
                }
                if gap < MIN_JAMB_FT {
                    return self.no(format!("{a}'s wall is {} ft inside {b}'s skin at {p}, too thin for a jamb ({MIN_JAMB_FT} ft); move the wall in", to_fixed(gap, 3)));
                }
                if gap < self.inset + 1e-3 && self.inset > 0.0 {
                    return self.no(format!("glass set in {} ft would come out of the wall at {p}, which is {} ft thick", f2(self.inset), f2(gap)));
                }
            }
        }
        Ok(())
    }

    fn cut_decals(&self, f: &Frame, cut_ids: &HashSet<PartId>, small: &Hole, inner_shapes: &[Shape], clear: f64, depths: &Depths<'_>, cuts: &mut Vec<(Rc<Body>, Cut)>) -> Result<(), SohError> {
        for p in live_of(self.d, &[DECAL]).into_iter().filter(|p| !cut_ids.contains(&p.id)) {
            let Some(m) = mesh_of(p).filter(|m| p.kind() == PartKind::List && m.faces() > 0) else { continue };
            if small.columns.misses(f, m) {
                continue;
            }
            let b = Rc::new(body_of(vec![p.clone()], part_name(p)));
            let on: Vec<FTri> = tris_of(f, &b.faces).into_iter().filter(|t| small.columns.boxes.iter().any(|x| meets(x, &t.q.uv))).collect();
            if on.is_empty() {
                continue;
            }
            let at_skin = on.iter().all(|t| (t.q.s[0] - depths.at_out(&t.q.uv[0])).abs() <= (t.q.s[0] - depths.at_in(&t.q.uv[0])).abs());
            let made;
            let hole = if at_skin {
                small
            } else {
                made = self.hole(inner_shapes)?;
                &made
            };
            let c = self.cut_body(f, &b, &[], &small.lines, &small.shapes, hole, clear, depths)?;
            if c.faces.len() != b.faces.len() || c.faces.iter().enumerate().any(|(i, x)| x.own != Some(i as u32)) {
                cuts.push((b, c));
            }
        }
        Ok(())
    }

    /// The glass, the lining, the frames and the bars, and the walls as cut: put in the design, and looked through.
    fn glaze(&self, f: &Frame, cuts: &[(Rc<Body>, Cut)], glass_wall: &Wall, depths: &Depths<'_>, inner_shapes: &[Shape], splay: bool, lip: f64, cut_ids: &HashSet<PartId>) -> Result<InTurnResult, Halt> {
        let what = self.what;
        let shapes = &self.shapes;
        let pieces_of = |w: &Wall| cuts.iter().find(|c| Rc::ptr_eq(&c.0, &w.body)).map_or(&[][..], |c| &c.1.pieces);
        let attr_at = |w: &Wall| w.body.faces[w.sheet[0].face as usize].attr.clone();
        let solid_patch = |p: &FaceAttr| FaceAttr { opacity: p.opacity.or(Some(1.0)), ..*p };
        let glass_part = &glass_wall.body.parts[0];
        let glass_pieces = pieces_of(glass_wall);
        // How much texture a foot of the skin takes, for what is made round the opening.
        let t0 = &glass_wall.sheet[0];
        let uv_a = area_of(&[t0.t.v[0].uv, t0.t.v[1].uv, t0.t.v[2].uv]).abs();
        let ft_a = length(&cross(&sub(t0.pos(1), t0.pos(0)), &sub(t0.pos(2), t0.pos(0)))) / 2.0;
        let per_ft = if uv_a > 1e-9 && ft_a > 1e-9 { (uv_a / ft_a).sqrt() } else { 0.25 };
        let skin_attr = attr_at(glass_wall);
        let walls = &self.walls;
        let group = self
            .group
            .clone()
            .or_else(|| walls.room.as_ref().and_then(|p| group_of(p)))
            .or_else(|| walls.through.first().and_then(|p| group_of(p)))
            .or_else(|| group_of(glass_part))
            .filter(|g| !g.is_empty());
        let stand = Stand::new(f, glass_pieces, 1.0);
        let jamb_attr = attr_with(&skin_attr, &solid_patch(&self.jamb))?;
        let mut linings: Vec<WFace> = vec![];
        for (w, s) in shapes.iter().enumerate() {
            let is_opening = |c: &Cls| c.w == w && c.kind != Kind::Rim;
            for (wall, list) in depths.inner.iter().map(|x| (*x, &inner_shapes[w].opening)).chain(depths.outer.iter().map(|x| (*x, &s.opening))) {
                let open = pieces_of(wall).iter().filter(|p| p.cls.as_ref().is_some_and(is_opening));
                let got = open.fold(0.0, |x, p| x + area_of(&p.nodes.map(|q| q.uv)).abs());
                let round = sides(list).fold(0.0, |x, (p, q)| x + apart2(p, q));
                if (got - area_of(list)).abs() > opening_slack(round) {
                    return Err(Halt::BadCut(SohError::new(format!("{what}: only {} ft² of the opening's {} ft² could be cut out of {}; its faces there don't meet cleanly", f2(got), f2(area_of(list)), wall.body.name))));
                }
            }
            if let (Some(i), Some(o)) = (depths.inner, depths.outer) {
                let (a, b) = (loop_of(pieces_of(i), &is_opening, what)?, loop_of(pieces_of(o), &is_opening, what)?);
                linings.extend(lining(f, &s.opening, &inner_shapes[w].opening, &a, &b, lip, &stand, per_ft, &jamb_attr));
            }
        }
        let no_smooth = HashMap::new();
        let mut smooth: HashMap<PosKey, Vec3> = HashMap::new();
        if self.smooth {
            for p in glass_pieces.iter().filter(|p| p.cls.is_some_and(|c| c.kind != Kind::Rim)) {
                let m = tri_normal(&p.t.pos());
                for x in &p.nodes {
                    let s = smooth.entry(pos_key(&x.pos)).or_default();
                    *s = add(s, &m);
                }
            }
            smooth.values_mut().for_each(|m| *m = scale(m, 1.0 / js_max(1e-9, length(m))));
        }
        let glass_patch = FaceAttr { opacity: Some(self.opacity as f32), ..self.glass };
        let pane_faces = |is: Is<'_>| -> Result<Vec<WFace>, SohError> {
            let ps = || glass_pieces.iter().filter(|p| p.cls.as_ref().is_some_and(|c| c.kind == Kind::Pane && is(c)));
            let attr = |p: &Piece| attr_with(&p.attr, &glass_patch);
            let mut out = plate(&stand, ps(), -self.inset, false, &smooth, &attr)?;
            if self.opacity < 1.0 {
                out.extend(plate(&stand, ps(), -self.inset, true, &smooth, &attr)?);
            }
            Ok(out)
        };
        let mut glass_sets: Vec<Vec<WFace>> = vec![];
        match self.panes {
            AddWindowOptionsPanes::All => glass_sets.push(pane_faces(&|_| true)?),
            AddWindowOptionsPanes::Each => {
                for w in 0..shapes.len() {
                    glass_sets.push(pane_faces(&|c| c.w == w)?);
                }
            }
            AddWindowOptionsPanes::Pane => {
                let ids: BTreeSet<(usize, i64)> = glass_pieces.iter().filter_map(|p| p.cls).filter(|c| c.kind == Kind::Pane).map(|c| (c.w, c.pane)).collect();
                for id in ids {
                    glass_sets.push(pane_faces(&|c| (c.w, c.pane) == id)?);
                }
            }
        }
        let mut extras: Vec<(Vec<WFace>, Option<String>)> = vec![];
        if let Some((looks, _, rim_d)) = &self.frame {
            let patch = solid_patch(looks);
            let is_rim = |c: &Cls| c.kind == Kind::Rim;
            let mut rim_on = |wall: &Wall, group: Option<String>| -> Result<(), SohError> {
                let ps = pieces_of(wall);
                let here = Stand::new(f, ps, wall.side);
                let off = wall.side * rim_d;
                let mut faces = plate(&here, ps.iter().filter(|p| p.cls.as_ref().is_some_and(is_rim)), off, false, &no_smooth, &|p| attr_with(&p.attr, &patch))?;
                faces.extend(skirt(f, &here, ps, &is_rim, &|_, _| 0.0, off, per_ft, &attr_with(&attr_at(wall), &patch)?));
                extras.push((faces, group));
                Ok(())
            };
            if let Some(o) = depths.outer.filter(|_| self.side != AddWindowOptionsFrameSide::Inside) {
                rim_on(o, walls.hulls.first().and_then(|h| group_of(h)))?;
            }
            if let Some(i) = depths.inner.filter(|_| self.side != AddWindowOptionsFrameSide::Outside || depths.outer.is_none()) {
                rim_on(i, group_of(&i.body.parts[0]))?;
            }
        }
        if self.has_bars {
            let is_bar = |c: &Cls| c.kind == Kind::Bar;
            let patch = solid_patch(&self.bars);
            let front = js_min(0.05, self.bar_depth / 4.0);
            let s1 = -self.inset + front;
            let s0 = -self.inset + front - self.bar_depth;
            let both = depths.inner.is_some() && depths.outer.is_some() && !splay && f.eye.is_none();
            // Where a bar meets the opening's edge it stops at the lining.
            let ends = |a: &Node, b: &Node| {
                let m = [(a.uv[0] + b.uv[0]) / 2.0, (a.uv[1] + b.uv[1]) / 2.0];
                let on_edge = shapes.iter().any(|s| {
                    sides(&s.opening).any(|(p, q)| {
                        let l = apart2(q, p);
                        let k = ((m[0] - p[0]) * (q[0] - p[0]) + (m[1] - p[1]) * (q[1] - p[1])) / (l * l);
                        k > 0.0 && k < 1.0 && turn(p, q, &m).abs() / l < 2.0 * CUT_SNAP_FT
                    })
                });
                if on_edge && both { js_min(0.0, s1) } else { s0 }
            };
            let ps = || glass_pieces.iter().filter(|p| p.cls.as_ref().is_some_and(is_bar));
            let attr = |p: &Piece| attr_with(&p.attr, &patch);
            let mut faces = plate(&stand, ps(), s1, false, &no_smooth, &attr)?;
            faces.extend(plate(&stand, ps(), s0, true, &no_smooth, &attr)?);
            let bars: Vec<Piece> = ps().map(|p| Piece { cls: p.cls, nodes: p.nodes, t: p.t.clone(), attr: p.attr.clone() }).collect();
            faces.extend(skirt(f, &stand, &bars, &is_bar, &ends, s1, per_ft, &attr_with(&skin_attr, &patch)?));
            extras.push((faces, group.clone()));
        }
        // The parts whose faces changed.
        let mut made: Vec<(Arc<Part>, Arc<Mesh>)> = vec![];
        for (b, c) in cuts {
            let mut start = 0;
            for (i, part) in b.parts.iter().enumerate() {
                let Some(m) = mesh_of(part) else { continue };
                let mut faces: Vec<&WFace> = c.faces.iter().zip(&c.owner).filter(|x| *x.1 == i as u32).map(|x| x.0).collect();
                if walls.hulls.first().is_some_and(|h| Arc::ptr_eq(h, part)) {
                    faces.extend(&linings);
                }
                if faces.len() != m.faces() as usize || faces.iter().enumerate().any(|(k, x)| x.own != Some(start + k as u32)) {
                    made.push((part.clone(), mesh_from(&faces, Some((m, start)))));
                }
                start += m.faces();
            }
        }
        let wall_parts: Vec<&Arc<Part>> = [depths.inner, depths.outer].into_iter().flatten().flat_map(|w| &w.body.parts).collect();
        let is_wall = |p: &Arc<Part>| wall_parts.iter().any(|w| Arc::ptr_eq(w, p));
        let (mut before, mut after) = (vec![], vec![]);
        for (p, m) in made.iter().filter(|x| is_wall(&x.0)) {
            before.extend(mesh_of(p).into_iter().flat_map(|m| mesh_tris(m)));
            after.extend(mesh_tris(m));
        }
        if depths.inner.is_none() || depths.outer.is_none() {
            after.extend(glass_pieces.iter().filter(|p| p.cls.is_some_and(|c| c.kind != Kind::Rim)).map(|p| p.t.pos()));
        }
        if let Some((a, b)) = new_gap(&before, &after) {
            let names: Vec<&str> = [depths.inner, depths.outer].into_iter().flatten().map(|w| &w.body.name[..]).collect();
            return Err(Halt::BadCut(SohError::new(format!(
                "{what}: the cut would leave a gap at {}, where the faces of {} don't meet cleanly; move or resize the window a little, or mend the faces there",
                at3(&lerp(&a, &b, 0.5)),
                names.join(" and ")
            ))));
        }
        let mut result = InTurnResult::start(self.d);
        for (p, m) in &made {
            result = result.step(|d| replace_geometry(d, p.id, m, &ReplaceGeometryOpts::default()))?;
        }
        let parts = glass_sets.iter().map(|g| (WINDOW, g, group.clone())).chain(extras.iter().map(|(e, g)| (MESH, e, g.clone().filter(|g| !g.is_empty()))));
        for (ty, faces, group) in parts.filter(|x| !x.1.is_empty()) {
            let faces = mesh_from(&faces.iter().collect::<Vec<_>>(), None);
            let opts = NewPartOptions { group, operator: None };
            result = result.step(|d| add_part(d, &new_part(d, &TypeOrName::Type(f64::from(ty)), &PartGeometry::Faces { faces }, None, &opts)?))?;
        }
        if !self.allow_blind && self.opacity < SOLID_OPACITY {
            self.look_through(f, &result.design, depths, &is_wall, cut_ids)?;
        }
        Ok(result)
    }

    /// Refuses a window that sees nothing, or can't be seen into, for a part before or behind it.
    fn look_through(&self, f: &Frame, made: &Arc<Design>, depths: &Depths<'_>, is_wall: &dyn Fn(&Arc<Part>) -> bool, cut_ids: &HashSet<PartId>) -> Result<(), Halt> {
        let mut solids = solids_in(made)?;
        solids.retain(|t| self.d.parts.held(t.part.id).is_some());
        let n = if self.shapes.len() > 8 { 2 } else { 4 };
        let hull = self.walls.hulls.first();
        for (w, s) in self.shapes.iter().enumerate() {
            let b = box2(&s.opening);
            let share = |i: i32| (f64::from(i) + 0.53) / (f64::from(n) + 0.06);
            let spots = (0..n).flat_map(|i| (0..n).map(move |j| (i, j))).map(|(i, j)| [b[0] + share(i) * (b[1] - b[0]), b[2] + share(j) * (b[3] - b[2])]);
            let mut on: Vec<Vec2> = spots.filter(|q| inside(&s.opening, q)).collect();
            if on.is_empty() {
                on.push(self.mids[w]);
            }
            let which = if self.shapes.len() > 1 { format!("window {} of the row", w + 1) } else { "the window".to_owned() };
            // The part that hides it, when hardly a line gets past, and how far off that is.
            let test = |dirs: &dyn Fn(&Vec2) -> Vec<Vec3>, far: &dyn Fn(&Vec2) -> f64, how: Facing, skip: &dyn Fn(&Arc<Part>) -> bool| -> Option<(Arc<Part>, f64)> {
                let mut by: JsMap<PartId, (Arc<Part>, u32, f64)> = JsMap::new();
                let list: Vec<&Solid> = solids.iter().filter(|t| !skip(&t.part)).collect();
                let (mut met, mut all) = (0.0, 0.0);
                for q in &on {
                    let start = sub(&f.point(q, depths.at_out(q)), &scale(&f.m, self.inset));
                    for dir in dirs(q) {
                        all += 1.0;
                        let Some((k, part)) = first_met(list.iter().copied(), &start, &dir, self.inset + 1e-3, how).filter(|h| !(h.0 > far(q))) else { continue };
                        met += 1.0;
                        let x = by.get_or_set(part.id, || (part.clone(), 0, f64::INFINITY));
                        x.1 += 1;
                        x.2 = js_min(x.2, k);
                    }
                }
                if met <= (1.0 - SEEN_SHARE) * all {
                    return None;
                }
                let mut worst: Option<&(Arc<Part>, u32, f64)> = None;
                for x in by.values() {
                    if worst.is_none_or(|y| x.1 > y.1 || (x.1 == y.1 && x.2 < y.2)) {
                        worst = Some(x);
                    }
                }
                worst.map(|x| (x.0.clone(), x.2))
            };
            let slant = tan(PI / 6.0);
            let fan = |q: &Vec2| {
                let l = f.line(q);
                let (u, v) = (scale(&f.u, slant), scale(&f.v, slant));
                vec![l, add(&l, &u), sub(&l, &u), add(&l, &v), sub(&l, &v)]
            };
            let deep = |q: &Vec2| length(&sub(&f.point(q, depths.at_out(q)), &f.point(q, depths.at_in(q))));
            const WAYS: &str = "; blind: 'allow' makes it all the same";
            if let Some(hull) = hull {
                let hint = |p: &Part| if p.ty == HULL { format!(". If hull {} is the skin meant, name it as the hull instead of hull {}", p.id, hull.id) } else { String::new() };
                if let Some((p, off)) = test(&fan, &|_| f64::INFINITY, Facing::Front, &|_| false) {
                    return self.no(format!("{which} would look into {}, {} ft outside it, and see nothing else{}{WAYS}", part_name(&p), f2(off), hint(&p)));
                }
                if let Some((p, off)) = test(&fan, &|_| f64::INFINITY, Facing::Back, &|_| false) {
                    return self.no(format!("{which} would be hidden from outside by {}, {} ft outside it, which isn't cut{}{WAYS}", part_name(&p), f2(off), hint(&p)));
                }
            }
            if let Some(inner) = depths.inner {
                let back = |q: &Vec2| vec![scale(&f.line(q), -1.0)];
                if let Some((p, off)) = test(&back, &|q| deep(q) + BLIND_IN_FT, Facing::Either, &|p| is_wall(p) || cut_ids.contains(&p.id)) {
                    let hint = if p.ty == MESH { "; move it, or cut it open" } else { "" };
                    return self.no(format!("{which} would be hidden from inside by {}, {} ft inside {}'s wall{hint}{WAYS}", part_name(&p), f2(js_max(0.0, off - deep(&self.mids[w]))), inner.body.name));
                }
            }
        }
        Ok(())
    }
}

/// How far out the walls are at a point of the opening.
struct Depths<'a> {
    inner: Option<&'a Wall>,
    outer: Option<&'a Wall>,
    /// The inner wall, or the skin where there is none; and the other way round.
    near: &'a Wall,
    far: &'a Wall,
}

impl Depths<'_> {
    fn at_in(&self, q: &Vec2) -> f64 {
        depth_at(&self.near.sheet, q)
    }

    fn at_out(&self, q: &Vec2) -> f64 {
        depth_at(&self.far.sheet, q)
    }
}

/// The faces as a mesh: those still whole as the part has them, `own` being its mesh and the place of its first face among its wall's.
/// What is left of a face the user had is one face still; pieces apart from each other are parted by the runner
/// (model/faces_kept.rs).
fn mesh_from(faces: &[&WFace], own: Option<(&Arc<Mesh>, u32)>) -> Arc<Mesh> {
    let mut b = MeshBuilder::new(faces.iter().map(|x| x.tris.len()).sum(), faces.len());
    for x in faces {
        if let (Some(i), Some((m, start))) = (x.own, own) {
            b.copy_face(m, i - start);
            continue;
        }
        for v in x.tris.iter().flat_map(|t| t.filed()) {
            b.corner(v.pos, v.normal, v.uv, &v.extra);
        }
        b.face(x.kind, &x.attr, &[], None);
    }
    if let Some((m, start)) = own {
        let whole: HashSet<u32> = faces.iter().filter_map(|x| x.own).collect();
        let cut = user_faces(m, start).into_iter().zip(start..).filter(|(_, i)| !whole.contains(i)).map(|x| x.0.number);
        let mut left: BTreeMap<u32, Vec<u32>> = cut.map(|n| (n, vec![])).collect();
        for (k, x) in faces.iter().enumerate() {
            if let Some(l) = x.of.and_then(|of| left.get_mut(&of.number)) {
                l.push(k as u32);
            }
        }
        left.into_values().for_each(|l| b.one_face(l));
    }
    b.finish(own.map(|x| x.0))
}

// ------------------------------------------------------------------ the windscreen

fn make_windscreen(d: &Arc<Design>, where_: &WindowIn, at: &Result<WindscreenAt, SohError>, opts: &Result<AddWindowOptions, SohError>) -> Result<InTurnResult, SohError> {
    let what = WINDSCREEN;
    let walls = walls_of(d, where_, what)?;
    if walls.hulls.is_empty() || (walls.room.is_none() && walls.through.is_empty()) {
        return no(what, "it needs the room it is seen from and the hull it is cut in: { room, hull }");
    }
    let at = at.as_ref().map_err(Clone::clone)?;
    if opts.as_ref().is_ok_and(|o| o.row.is_some()) {
        return no(what, "a windscreen is one opening, not a row");
    }
    if !finite3(&at.eye) {
        return no(what, "eye must be a point [x, y, z] of finite numbers");
    }
    let unit = |v: Vec3, name: &str| if finite3(&v) && length(&v) > 1e-9 { Ok(unit_recip(&v)) } else { no(what, format!("{name} must be a vector [x, y, z]")) };
    let aim = unit(at.aim.unwrap_or([0.0, 1.0, 0.0]), "aim")?;
    let up0 = unit(at.up.unwrap_or([0.0, 0.0, 1.0]), "up")?;
    let r0 = cross(&aim, &up0);
    if length(&r0) < 1e-3 {
        return no(what, "up must not be along the aim");
    }
    let right = unit_recip(&r0);
    let up = cross(&right, &aim);
    let slope = |v: f64, name: &str| if (1.0..=75.0).contains(&v) { Ok(tan((v * PI) / 180.0)) } else { no(what, format!("{name} must be 1 to 75 degrees")) };
    let (x0, x1) = (-slope(at.left, "left")?, slope(at.right, "right")?);
    let (y1, y0) = (slope(at.upward, "upward")?, -slope(at.downward, "downward")?);
    let skin: Vec<Solid> = walls.hulls.iter().filter_map(|h| mesh_of(h)).flat_map(|m| mesh_tris(m)).filter_map(|t| solid(&walls.hulls[0], t)).collect();
    let far = first_met(skin.iter(), &at.eye, &aim, 2.0 * NEAR_EYE, Facing::Back).map_or(8.0, |h| h.0);
    // As seen from outside, so right is left.
    let (lo, hi) = ([-x1 * far, y0 * far], [-x0 * far, y1 * far]);
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
    let r = if at.radius.is_none() { 0.0 } else { size(at.radius, "radius", 0.0, js_min(w, h) / 2.0, what)? };
    let polygon = rounded_rect(w, h, if r > 0.0 && r < 4.0 * SNAP_FT { 0.0 } else { r }).iter().map(|q| [q[0] + mid[0], q[1] + mid[1]]).collect();
    let at2 = WindowAt { center: add(&at.eye, &scale(&aim, far)), width: None, height: None, radius: None, polygon: Some(polygon), direction: None, up: Some(up) };
    let opts = opts.clone().map(|o| AddWindowOptions { jamb: Some(AddWindowOptionsJamb { eye: Some(at.eye), ..o.jamb.unwrap_or_default() }), ..o });
    opts.and_then(|o| make_window(d, where_, &at2, &o, what)).map_err(|e| {
        if e.kind != "SohError" {
            return e;
        }
        let [l, r, u, w] = [at.left, at.right, at.upward, at.downward].map(to_js_string);
        SohError::new(format!("{} (asked for {l}° left, {r}° right, {u}° up and {w}° down)", e.message))
    })
}

// ------------------------------------------------------------------ reading what a caller gives

macro_rules! painted {
    ($($t:ty),+) => {
        $(impl $t {
            fn paint(&self) -> WindowPaint {
                WindowPaint { slot: self.slot, color: self.color, color_theme: self.color_theme, self_illumination: self.self_illumination, shine: self.shine, reflectivity: self.reflectivity }
            }
        })+
    };
}
painted!(AddWindowOptionsGlass, AddWindowOptionsJamb, AddWindowOptionsFrame, AddWindowOptionsMullions);

const OPTION_NAMES: &[&str] = &["glass", "jamb", "frame", "mullions", "row", "panes", "blind", "group"];
const LOOKS: [&str; 8] = ["slot", "colour", "color", "colourTheme", "colorTheme", "selfIllumination", "shine", "reflectivity"];
const GLASS_NAMES: [&str; 4] = ["opacity", "inset", "plating", "smooth"];
const MEANT: &[(&str, &str)] = &[
    ("tint", "colour"),
    ("paint", "colour"),
    ("transparency", "opacity"),
    ("alpha", "opacity"),
    ("texture", "slot"),
    ("texIndex", "slot"),
    ("glow", "selfIllumination"),
    ("w", "width"),
    ("h", "height"),
    ("size", "width"),
    ("centre", "center"),
    ("dir", "direction"),
    ("normal", "direction"),
    ("bars", "mullions"),
    ("rim", "frame"),
    ("rooms", "room"),
    ("hulls", "hull"),
    ("walls", "through"),
    ("angle", "splay"),
    ("corner", "radius"),
];

/// A field that isn't left out.
fn given<'v>(o: &'v Map, k: &str) -> Option<&'v Value> {
    o.get(k).filter(|v| **v != Value::Undef)
}

/// A number, NaN for anything else: the checks refuse it in their own words.
fn num(v: &Value) -> f64 {
    if let Value::Num(x) = v { *x } else { f64::NAN }
}

fn num_of(o: &Map, k: &str) -> Option<f64> {
    given(o, k).map(num)
}

/// The same where null goes for left out.
fn num_or(o: &Map, k: &str) -> Option<f64> {
    given(o, k).filter(|v| **v != Value::Null).map(num)
}

fn numbers<const N: usize>(v: &Value) -> [f64; N] {
    match v {
        Value::List(l) if l.len() == N => std::array::from_fn(|i| num(&l[i])),
        _ => [f64::NAN; N],
    }
}

fn point_or(o: &Map, k: &str) -> Option<Vec3> {
    given(o, k).filter(|v| **v != Value::Null).map(numbers)
}

fn object<'v>(v: &'v Value, what: &str, how: &str) -> Result<&'v Map, SohError> {
    if let Value::Obj(o) = v { Ok(o) } else { no(what, how) }
}

fn word<T>(v: Option<&Value>, from: fn(&str) -> Option<T>, what: &str, how: &str) -> Result<Option<T>, SohError> {
    match v {
        None => Ok(None),
        Some(Value::Str(s)) if from(s).is_some() => Ok(from(s)),
        Some(_) => no(what, how),
    }
}

/// An options object of its own among a window's, with the looks in it.
fn looks_in<'v>(o: &'v Map, name: &str, more: &[&str], what: &str) -> Result<Option<(&'v Map, WindowPaint)>, SohError> {
    let Some(v) = given(o, name) else { return Ok(None) };
    let o = object(v, what, &format!("{name} must be an object"))?;
    check_names(o, &[&LOOKS[..], more].concat(), name, what, MEANT, None)?;
    let slot = match num_of(o, "slot") {
        None => None,
        Some(x) if x.fract() == 0.0 && (0.0..=15.0).contains(&x) => Some(x as u8),
        Some(_) => return no(what, format!("{name}.slot must be a texture slot, 0 to 15")),
    };
    if given(o, "colour").is_some() && given(o, "color").is_some() {
        return no(what, format!("{name} has both colour and color, which are the same thing"));
    }
    let paint = WindowPaint {
        slot,
        color: point_or(o, "colour").or_else(|| point_or(o, "color")),
        color_theme: num_or(o, "colourTheme").or_else(|| num_or(o, "colorTheme")),
        self_illumination: num_of(o, "selfIllumination"),
        shine: num_of(o, "shine"),
        reflectivity: num_of(o, "reflectivity"),
    };
    Ok(Some((o, paint)))
}

const WINDOW_WHAT: &str = "can't add the window";
const WINDSCREEN: &str = "can't add the windscreen";

/// `place` begins the refusal, for this and the other three: "can't add the window".
impl FromValue for WindowIn {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let o = object(v, place, "say which room and hull it is in: { room?, hull?, through? }")?;
        check_names(o, &["room", "hull", "through"], "where it is", place, MEANT, None)?;
        let id = |v: &Value, name: &str| part_id(num(v), name, place);
        Ok(WindowIn {
            room: given(o, "room").map(|v| id(v, "room")).transpose()?,
            hull: match given(o, "hull") {
                None => vec![],
                Some(Value::List(l)) => l.iter().map(|v| id(v, "hull")).collect::<Result<_, _>>()?,
                Some(v) => vec![id(v, "hull")?],
            },
            through: match given(o, "through") {
                None => None,
                Some(Value::List(l)) => Some(l.iter().map(num).collect()),
                Some(_) => return no(place, "through must be a list of part ids"),
            },
        })
    }
}

impl FromValue for WindowAt {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let o = object(v, place, "its place must be { center, width, height, ... }")?;
        check_names(o, &["center", "width", "height", "radius", "polygon", "direction", "up"], "its place", place, MEANT, None)?;
        Ok(WindowAt {
            center: given(o, "center").map_or([f64::NAN; 3], numbers),
            width: num_of(o, "width"),
            height: num_of(o, "height"),
            radius: num_of(o, "radius"),
            polygon: given(o, "polygon").map(|p| if let Value::List(l) = p { l.iter().map(numbers).collect() } else { vec![] }),
            direction: given(o, "direction").map(|d| match d {
                Value::Str(s) if s == "skin" => WindowAtDirection::Skin,
                Value::Str(s) if s == "straight" => WindowAtDirection::Straight,
                d => WindowAtDirection::Point(numbers(d)),
            }),
            up: given(o, "up").map(numbers),
        })
    }
}

impl FromValue for AddWindowOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let what = place;
        let o = object(v, what, "options must be an object")?;
        let glass_names = [&LOOKS[..], &GLASS_NAMES].concat();
        let hint = |k: &str| like_name(k, &glass_names, MEANT).map(|x| format!("glass: {{ {x} }}"));
        check_names(o, OPTION_NAMES, "a window", what, MEANT, Some(&hint))?;
        let flag = |o: &Map, k: &str| match given(o, k) {
            None => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            Some(_) => no(what, format!("glass.{k} must be true or false")),
        };
        let glass = match looks_in(o, "glass", &GLASS_NAMES, what)? {
            None => None,
            Some((o, WindowPaint { slot, color, color_theme, self_illumination, shine, reflectivity })) => Some(AddWindowOptionsGlass {
                slot, color, color_theme, self_illumination, shine, reflectivity,
                opacity: num_of(o, "opacity"),
                inset: num_of(o, "inset"),
                plating: flag(o, "plating")?,
                smooth: flag(o, "smooth")?,
            }),
        };
        let jamb = looks_in(o, "jamb", &["splay", "eye"], what)?.map(|(o, WindowPaint { slot, color, color_theme, self_illumination, shine, reflectivity })| AddWindowOptionsJamb {
            slot, color, color_theme, self_illumination, shine, reflectivity,
            splay: num_or(o, "splay"),
            eye: given(o, "eye").map(numbers),
        });
        let frame = match looks_in(o, "frame", &["width", "depth", "side"], what)? {
            None => None,
            Some((o, WindowPaint { slot, color, color_theme, self_illumination, shine, reflectivity })) => Some(AddWindowOptionsFrame {
                slot, color, color_theme, self_illumination, shine, reflectivity,
                width: num_of(o, "width").unwrap_or(f64::NAN),
                depth: num_of(o, "depth"),
                side: word(given(o, "side").filter(|v| **v != Value::Null), AddWindowOptionsFrameSide::from_name, what, "frame.side must be 'outside', 'inside' or 'both'")?,
            }),
        };
        let mullions = looks_in(o, "mullions", &["vertical", "horizontal", "width", "depth"], what)?.map(|(o, WindowPaint { slot, color, color_theme, self_illumination, shine, reflectivity })| AddWindowOptionsMullions {
            slot, color, color_theme, self_illumination, shine, reflectivity,
            vertical: num_or(o, "vertical"),
            horizontal: num_or(o, "horizontal"),
            width: num_of(o, "width"),
            depth: num_of(o, "depth"),
        });
        let row = match given(o, "row") {
            None => None,
            Some(v) => {
                let row = object(v, what, &format!("row.count must be a whole number from 1 to {MAX_WINDOWS}"))?;
                check_names(row, &["count", "spacing", "along"], "row", what, MEANT, None)?;
                let along = word(given(row, "along"), AddWindowOptionsRowAlong::from_name, what, "row.along must be 'across' or 'up'")?;
                Some(AddWindowOptionsRow { count: num_of(row, "count").unwrap_or(f64::NAN), spacing: num_of(row, "spacing").unwrap_or(f64::NAN), along })
            }
        };
        let not_null = |k: &str| given(o, k).filter(|v| **v != Value::Null);
        Ok(AddWindowOptions {
            glass,
            jamb,
            frame,
            mullions,
            row,
            panes: word(not_null("panes"), AddWindowOptionsPanes::from_name, what, "panes must be 'each', 'all' or 'pane'")?,
            blind: word(not_null("blind"), AddWindowOptionsBlind::from_name, what, "blind must be 'refuse' or 'allow'")?,
            group: match given(o, "group") {
                None => None,
                Some(Value::Str(s)) => Some(s.clone()),
                Some(_) => return no(what, "group must be text"),
            },
        })
    }
}

impl FromValue for WindscreenAt {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let o = object(v, place, "its place must be { eye, left, right, upward, downward }")?;
        check_names(o, &["eye", "aim", "up", "left", "right", "upward", "downward", "radius"], "its place", place, MEANT, None)?;
        let n = |k: &str| num_of(o, k).unwrap_or(f64::NAN);
        Ok(WindscreenAt {
            eye: given(o, "eye").map_or([f64::NAN; 3], numbers),
            aim: point_or(o, "aim"),
            up: point_or(o, "up"),
            left: n("left"),
            right: n("right"),
            upward: n("upward"),
            downward: n("downward"),
            radius: num_of(o, "radius"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::faces::tests::joined_box;
    use crate::model::edit::{run, Edit};
    use crate::model::testing::{design, plain};

    #[test]
    fn a_joined_wall_with_a_window_is_one_face_with_a_hole() {
        let m = joined_box();
        let hull = Arc::new(plain(1, HULL, 0x11, PartBody::List { mesh: m.clone(), suffix: [].into() }));
        // Over the line where the two quads of the front meet, and wholly in one of them.
        for x in [4.0, 6.0] {
            let at = WindowAt { center: [x, 0.0, 2.0], width: Some(2.0), height: Some(1.0), radius: None, polygon: None, direction: None, up: None };
            let op = AddWindow {
                where_: WindowIn { room: None, hull: vec![PartId(1)], through: None },
                at: Ok(at),
                opts: Ok(AddWindowOptions { blind: Some(AddWindowOptionsBlind::Allow), ..AddWindowOptions::default() }),
            };
            let s = run(&Edit::internal(Arc::new(op)), &State::new(design(vec![hull.clone()]), Arc::default()), &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message)).state;
            let now = mesh_of(s.design().parts.held(PartId(1)).unwrap()).unwrap().clone();
            let mut loops: Vec<Vec<usize>> = faces_of(welded_view(&now)).all.iter().map(|f| f.loops.iter().map(Vec::len).collect()).collect();
            loops.sort();
            assert_eq!(loops.len(), 6, "{loops:?}");
            assert_eq!(loops.iter().filter(|l| l.len() == 2).count(), 1);
            // What was made again is lit as the wall was.
            let front = (0..now.corners_len() as u32).filter(|c| now.shape.pos.view().tri(c / 3).iter().all(|p| p[1] == 0.0));
            assert!(front.map(|c| *now.nrm.view().at(c)).all(|n| n[1] < -0.999));
        }
    }
}
